//! "Farms" (company) panel: my farm, members and ranks, invites, browse /
//! join / create farms, rename, open join, leave / disband.
//!
//! OWNER: worker W3. Contract: `AI/FARMS_MP_PLAN.md` ("Farms panel").
//! Design notes: `docs/ux/FARMS_UI.md`.
//!
//! The panel never touches the farm registry: it is fed a plain
//! [`FarmsView`] each tick and answers with at most one
//! [`voxel_farms::Command`] ([`FarmsOutcome::Command`]). One layout
//! function ([`FarmsUi::build`]) produces every rectangle; drawing and
//! hit-testing both walk its result, so what you see is what you click.

use voxel_engine::app::StepContext;
use voxel_engine::input::{InputState, KeyCode, MouseButton};
use voxel_farms::{Command, FARM_NAME_MAX, FARM_NAME_MIN, FarmId, NEW_FARM_START_PENCE, Rank};

use crate::text_field::{FieldEvent, TextField};
use crate::theme::{self, Color, Icon, Rect, State, Tone};
use crate::ui_draw::UiDraw;

// --- view data -----------------------------------------------------------------

/// One member row of my farm.
#[derive(Debug, Clone, PartialEq)]
pub struct MemberView {
    pub name: String,
    pub rank: Rank,
    pub online: bool,
    /// Leases the member holds now (the cap comes from [`Rank::lease_cap`]).
    pub leases: u32,
}

/// The farm I belong to.
#[derive(Debug, Clone, PartialEq)]
pub struct MyFarmView {
    pub id: FarmId,
    pub name: String,
    /// Colour slot 0..8 (`theme::farm_colour`).
    pub colour: u8,
    pub money_pence: i64,
    pub fields: u32,
    pub area_ha: f32,
    pub open_join: bool,
    /// The world's first farm: can't be disbanded.
    pub homestead: bool,
    pub members: Vec<MemberView>,
    /// Names I (my farm) have invited.
    pub outgoing: Vec<String>,
}

/// A farm in the browse list.
#[derive(Debug, Clone, PartialEq)]
pub struct FarmCard {
    pub id: FarmId,
    pub name: String,
    pub colour: u8,
    pub members: u32,
    pub fields: u32,
    pub open_join: bool,
    pub homestead: bool,
}

/// An invitation sent to me.
#[derive(Debug, Clone, PartialEq)]
pub struct InviteView {
    pub farm: FarmId,
    pub farm_name: String,
    pub colour: u8,
    pub from: String,
}

/// A connected player (for the invite list).
#[derive(Debug, Clone, PartialEq)]
pub struct OnlinePlayer {
    pub name: String,
    /// Their farm's name; `None` = visitor.
    pub farm: Option<String>,
}

/// Everything the panel shows. Built by the session every tick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FarmsView {
    /// My network name.
    pub me: String,
    pub is_host: bool,
    pub my_farm: Option<MyFarmView>,
    pub farms: Vec<FarmCard>,
    pub invites: Vec<InviteView>,
    pub online: Vec<OnlinePlayer>,
    /// A command is in flight: action buttons are disabled.
    pub pending: bool,
}

impl FarmsView {
    /// My rank in my farm.
    pub fn my_rank(&self) -> Option<Rank> {
        let farm = self.my_farm.as_ref()?;
        farm.members
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(&self.me))
            .map(|m| m.rank)
    }
}

/// What a tick asks the session to do.
#[derive(Debug, Clone, PartialEq)]
pub enum FarmsOutcome {
    None,
    Close,
    Command(Command),
}

// --- rules (pure) --------------------------------------------------------------

/// What a rank may do to another member (one table for buttons and tests).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemberActions {
    /// Promote / demote target: the rank to set.
    pub set_rank: Option<Rank>,
    pub make_leader: bool,
    pub kick: bool,
}

/// Leader: promote / demote, hand over leadership, kick anyone else.
/// Supervisor: kick Members. Member: nothing. Nobody acts on themselves.
pub fn member_actions(actor: Rank, target: Rank, is_self: bool) -> MemberActions {
    if is_self {
        return MemberActions::default();
    }
    match actor {
        Rank::Leader => MemberActions {
            set_rank: match target {
                Rank::Member => Some(Rank::Supervisor),
                Rank::Supervisor => Some(Rank::Member),
                Rank::Leader => None,
            },
            make_leader: target != Rank::Leader,
            kick: target != Rank::Leader,
        },
        Rank::Supervisor => MemberActions {
            kick: target == Rank::Member,
            ..MemberActions::default()
        },
        Rank::Member => MemberActions::default(),
    }
}

/// Why Leave is unavailable (`None` = allowed).
pub fn leave_block(rank: Rank, members: usize) -> Option<&'static str> {
    (rank == Rank::Leader && members > 1)
        .then_some("Make someone else Leader first, or disband the farm.")
}

/// Why Disband is unavailable (`None` = allowed).
pub fn disband_block(rank: Rank, homestead: bool) -> Option<&'static str> {
    if rank != Rank::Leader {
        Some("Only the Leader can disband the farm.")
    } else if homestead {
        Some("The homestead farm can't be disbanded.")
    } else {
        None
    }
}

/// Result of checking a farm name as it is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameCheck {
    Ok,
    Empty,
    TooShort,
    TooLong,
    BadChars,
    Taken,
}

impl NameCheck {
    pub fn is_ok(self) -> bool {
        self == NameCheck::Ok
    }

    pub fn message(self) -> String {
        match self {
            NameCheck::Ok => "Looks good".into(),
            NameCheck::Empty => format!("Pick a name ({FARM_NAME_MIN}–{FARM_NAME_MAX} characters)"),
            NameCheck::TooShort => format!("At least {FARM_NAME_MIN} characters"),
            NameCheck::TooLong => format!("At most {FARM_NAME_MAX} characters"),
            NameCheck::BadChars => "Letters, digits, spaces and ' - . & only".into(),
            NameCheck::Taken => "A farm with that name already exists".into(),
        }
    }
}

/// Characters a farm name may contain (typing filter).
pub fn filter_farm_name(c: char) -> Option<char> {
    (c.is_alphanumeric() || matches!(c, ' ' | '\'' | '-' | '.' | '&')).then_some(c)
}

/// Live validation of a farm name. `taken` answers "does a farm with this
/// (lower-cased, trimmed) name exist?".
pub fn check_farm_name(raw: &str, taken: impl Fn(&str) -> bool) -> NameCheck {
    let name = raw.trim();
    let n = name.chars().count();
    if n == 0 {
        NameCheck::Empty
    } else if n < FARM_NAME_MIN {
        NameCheck::TooShort
    } else if n > FARM_NAME_MAX {
        NameCheck::TooLong
    } else if name.chars().any(|c| filter_farm_name(c).is_none()) {
        NameCheck::BadChars
    } else if taken(&name.to_lowercase()) {
        NameCheck::Taken
    } else {
        NameCheck::Ok
    }
}

/// `£12,345` (pence shown only when non-zero).
pub fn money(pence: i64) -> String {
    let sign = if pence < 0 { "-" } else { "" };
    let abs = pence.unsigned_abs();
    let digits = (abs / 100).to_string();
    let mut pounds = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            pounds.push(',');
        }
        pounds.push(c);
    }
    if abs.is_multiple_of(100) {
        format!("{sign}£{pounds}")
    } else {
        format!("{sign}£{pounds}.{:02}", abs % 100)
    }
}

// --- state ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    MyFarm,
    AllFarms,
    Invites,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::MyFarm, Tab::AllFarms, Tab::Invites];

    pub fn label(self) -> &'static str {
        match self {
            Tab::MyFarm => "My Farm",
            Tab::AllFarms => "All Farms",
            Tab::Invites => "Invites",
        }
    }

    fn offset(self, by: i32) -> Tab {
        let i = Tab::ALL.iter().position(|t| *t == self).unwrap_or(0) as i32;
        Tab::ALL[(i + by).rem_euclid(3) as usize]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmKind {
    Leave,
    Disband,
    Kick(String),
    MakeLeader(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Confirm {
    kind: ConfirmKind,
    /// Keyboard focus: `true` = Cancel (the safe default).
    on_cancel: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Hit {
    None,
    Close,
    Tab(Tab),
    CreateField,
    Create,
    RenameStart,
    RenameField,
    RenameSave,
    RenameCancel,
    ToggleOpen,
    Join(FarmId),
    Accept(FarmId),
    Decline(FarmId),
    SetRank(String, Rank),
    MakeLeader(String),
    Kick(String),
    InvitePlayer(String),
    CancelInvite(String),
    Leave,
    Disband,
    Goto(Tab),
    ConfirmYes,
    ConfirmNo,
}

#[derive(Debug, Clone)]
struct Status {
    text: String,
    ok: bool,
    ttl: f32,
}

const STATUS_SECS: f32 = 7.0;

/// The panel's state. Lives in the session; cheap to clone.
#[derive(Debug, Clone)]
pub struct FarmsUi {
    open: bool,
    tab: Tab,
    scroll: f32,
    hover: Hit,
    pressed: bool,
    clock: f32,
    create: TextField,
    rename: TextField,
    renaming: bool,
    confirm: Option<Confirm>,
    status: Option<Status>,
}

impl Default for FarmsUi {
    fn default() -> Self {
        Self::new()
    }
}

// --- layout --------------------------------------------------------------------

const HEAD_H: f32 = 64.0;
const FOOT_H: f32 = 92.0;
const SIDE_PAD: f32 = 20.0;

struct Geo {
    k: f32,
    panel: Rect,
    tabs: [Rect; 3],
    content: Rect,
    footer_y: f32,
    close: Rect,
    leave: Rect,
    disband: Rect,
}

fn geo(surface: (u32, u32)) -> Geo {
    let k = theme::menu_k(surface);
    let (sw, sh) = (surface.0 as f32, surface.1 as f32);
    let w = (920.0 * k).min(sw - 24.0).max(320.0);
    let h = (sh - 56.0 * k).clamp(380.0, 840.0 * k).min(sh - 12.0);
    let x = ((sw - w) * 0.5).floor();
    let y = ((sh - h) * 0.5).floor();
    let pad = SIDE_PAD * k;
    let tab_y = y + HEAD_H * k + 12.0 * k;
    let tab_h = 38.0 * k;
    let tab_w = (150.0 * k).min((w - pad * 2.0 - 20.0 * k) / 3.0);
    let tabs =
        std::array::from_fn(|i| (x + pad + i as f32 * (tab_w + 10.0 * k), tab_y, tab_w, tab_h));
    let content_y = tab_y + tab_h + 12.0 * k;
    let footer_y = y + h - FOOT_H * k;
    let content = (
        x + pad,
        content_y,
        w - pad * 2.0,
        footer_y - content_y - 4.0 * k,
    );
    let bh = 46.0 * k;
    let by = footer_y + 34.0 * k;
    let close = (x + w - pad - 170.0 * k, by, 170.0 * k, bh);
    let leave = (x + pad, by, 230.0 * k, bh);
    let disband = (x + pad + 242.0 * k, by, 240.0 * k, bh);
    Geo {
        k,
        panel: (x, y, w, h),
        tabs,
        content,
        footer_y,
        close,
        leave,
        disband,
    }
}

fn modal_geo(surface: (u32, u32)) -> (Rect, Rect, Rect) {
    let k = theme::menu_k(surface);
    let w = (560.0 * k).min(surface.0 as f32 - 24.0);
    let h = 262.0 * k;
    let x = (surface.0 as f32 - w) * 0.5;
    let y = (surface.1 as f32 - h) * 0.5;
    let bh = 46.0 * k;
    let gap = 16.0 * k;
    let bw = (w - 48.0 * k - gap) * 0.5;
    let by = y + h - bh - 24.0 * k;
    (
        (x, y, w, h),
        (x + 24.0 * k, by, bw, bh),
        (x + 24.0 * k + bw + gap, by, bw, bh),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldId {
    Create,
    Rename,
}

#[derive(Debug, Clone)]
enum Cmd {
    Card(Rect),
    Well(Rect),
    Chip {
        r: Rect,
        colour: Color,
        letter: char,
    },
    Text {
        x: f32,
        cy: f32,
        size: f32,
        bold: bool,
        text: String,
        color: Color,
        max_w: f32,
    },
    TextRight {
        right: f32,
        cy: f32,
        size: f32,
        bold: bool,
        text: String,
        color: Color,
    },
    Pill {
        r: Rect,
        text: String,
        fill: Color,
        ink: Color,
        mark: Option<Icon>,
    },
    Dot {
        c: [f32; 2],
        r: f32,
        color: Color,
    },
    Icon {
        icon: Icon,
        c: [f32; 2],
        size: f32,
    },
    Heading {
        x: f32,
        cy: f32,
        w: f32,
        text: String,
        right: String,
    },
    Para {
        x: f32,
        top: f32,
        w: f32,
        size: f32,
        text: String,
        color: Color,
    },
    Field {
        which: FieldId,
        r: Rect,
        invalid: bool,
    },
    Button(usize),
    Badge {
        c: [f32; 2],
        r: f32,
        n: usize,
    },
}

#[derive(Debug, Clone)]
struct Item {
    r: Rect,
    hit: Hit,
    label: String,
    icon: Option<Icon>,
    tone: Tone,
    enabled: bool,
    reason: Option<&'static str>,
    /// Header / tab / footer item: not clipped to the scrolling area.
    fixed: bool,
    /// Text-field hotspot (not drawn as a button).
    field: Option<FieldId>,
    size: f32,
}

#[derive(Debug, Default)]
struct Frame {
    content: Vec<Cmd>,
    fixed: Vec<Cmd>,
    items: Vec<Item>,
    content_h: f32,
}

impl Frame {
    #[allow(clippy::too_many_arguments)]
    fn button(
        &mut self,
        fixed: bool,
        r: Rect,
        hit: Hit,
        label: &str,
        tone: Tone,
        enabled: bool,
        reason: Option<&'static str>,
        size: f32,
    ) {
        let idx = self.items.len();
        self.items.push(Item {
            r,
            hit,
            label: label.into(),
            icon: None,
            tone,
            enabled,
            reason: if enabled { None } else { reason },
            fixed,
            field: None,
            size,
        });
        if fixed {
            self.fixed.push(Cmd::Button(idx));
        } else {
            self.content.push(Cmd::Button(idx));
        }
    }

    fn with_icon(&mut self, icon: Icon) {
        if let Some(i) = self.items.last_mut() {
            i.icon = Some(icon);
        }
    }

    fn hotspot(&mut self, r: Rect, hit: Hit, field: FieldId, size: f32) {
        self.items.push(Item {
            r,
            hit,
            label: String::new(),
            icon: None,
            tone: Tone::Neutral,
            enabled: true,
            reason: None,
            fixed: false,
            field: Some(field),
            size,
        });
    }
}

/// Estimated button width (layout cannot measure text).
fn bw(k: f32, label: &str, size: f32) -> f32 {
    (label.chars().count() as f32 * size * 0.58 + 30.0 * k).max(72.0 * k)
}

fn pill_w(k: f32, label: &str, mark: bool) -> f32 {
    label.chars().count() as f32 * 8.2 * k + 24.0 * k + if mark { 20.0 * k } else { 0.0 }
}

fn rank_style(rank: Rank) -> (Color, Color) {
    match rank {
        Rank::Leader => (theme::rgb(236, 176, 48, 1.0), theme::rgb(40, 28, 4, 1.0)),
        Rank::Supervisor => (theme::rgb(64, 124, 214, 1.0), theme::WHITE),
        Rank::Member => (theme::rgb(92, 104, 108, 1.0), theme::INK),
    }
}

const OPEN_GREEN: Color = theme::rgb(58, 150, 82, 1.0);
const INVITE_ONLY: Color = theme::rgb(96, 108, 150, 1.0);

impl FarmsUi {
    pub fn new() -> Self {
        Self {
            open: false,
            tab: Tab::MyFarm,
            scroll: 0.0,
            hover: Hit::None,
            pressed: false,
            clock: 0.0,
            create: TextField::new(FARM_NAME_MAX, filter_farm_name),
            rename: TextField::new(FARM_NAME_MAX, filter_farm_name),
            renaming: false,
            confirm: None,
            status: None,
        }
    }

    /// Opens on "My Farm".
    pub fn open(&mut self) {
        self.open = true;
        self.tab = Tab::MyFarm;
        self.scroll = 0.0;
        self.hover = Hit::None;
        self.confirm = None;
        self.renaming = false;
        self.create.focused = false;
        self.rename.focused = false;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.confirm = None;
        self.renaming = false;
        self.create.focused = false;
        self.rename.focused = false;
        self.hover = Hit::None;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    #[allow(dead_code)] // used by tests / screenshots
    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn set_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.scroll = 0.0;
            self.create.focused = false;
            self.rename.focused = false;
            self.renaming = false;
        }
    }

    /// Result line from the host ("Farm created", an error…); shown for a
    /// few seconds in the footer.
    pub fn set_status(&mut self, text: impl Into<String>, ok: bool) {
        self.status = Some(Status {
            text: text.into(),
            ok,
            ttl: STATUS_SECS,
        });
    }

    /// Screenshots: open a confirmation without clicking.
    pub fn ask_for_shot(&mut self, kind: ConfirmKind) {
        self.confirm = Some(Confirm {
            kind,
            on_cancel: true,
        });
    }

    /// Screenshots: type into the create field.
    pub fn type_for_shot(&mut self, text: &str) {
        self.create.set_text(text);
        self.create.focused = true;
    }

    #[allow(dead_code)] // used by tests / screenshots
    pub fn confirm_open(&self) -> bool {
        self.confirm.is_some()
    }

    #[allow(dead_code)] // used by tests / screenshots
    pub fn renaming(&self) -> bool {
        self.renaming
    }

    #[allow(dead_code)] // used by tests / screenshots
    pub fn create_text(&self) -> &str {
        self.create.text()
    }

    /// Drops state that no longer fits the view (left the farm, lost rank).
    fn sync(&mut self, view: &FarmsView) {
        let rank = view.my_rank();
        if rank != Some(Rank::Leader) {
            self.renaming = false;
            self.rename.focused = false;
        }
        if view.my_farm.is_some() {
            self.create.focused = false;
        } else if self.confirm.is_some() {
            // Left or disbanded while a confirmation was up.
            self.confirm = None;
        }
        if let Some(c) = &self.confirm {
            let gone = match &c.kind {
                ConfirmKind::Kick(n) | ConfirmKind::MakeLeader(n) => view
                    .my_farm
                    .as_ref()
                    .is_none_or(|f| !f.members.iter().any(|m| m.name.eq_ignore_ascii_case(n))),
                _ => false,
            };
            if gone {
                self.confirm = None;
            }
        }
    }

    fn name_check(&self, raw: &str, view: &FarmsView, own: Option<&str>) -> NameCheck {
        check_farm_name(raw, |lower| {
            view.farms.iter().any(|f| {
                f.name.to_lowercase() == lower
                    && own.is_none_or(|o| !o.eq_ignore_ascii_case(&f.name))
            })
        })
    }

    // --- frame ---------------------------------------------------------------------

    fn build(&self, view: &FarmsView, surface: (u32, u32)) -> Frame {
        let g = geo(surface);
        let k = g.k;
        let mut f = Frame::default();
        let busy = view.pending;
        // Header (right side).
        let (px, py, pw, _) = g.panel;
        let cy = py + HEAD_H * k * 0.5 + 2.0;
        let right = px + pw - 24.0 * k;
        match &view.my_farm {
            Some(farm) => {
                f.fixed.push(Cmd::TextRight {
                    right,
                    cy,
                    size: 20.0 * k,
                    bold: true,
                    text: money(farm.money_pence),
                    color: theme::GOLD,
                });
                f.fixed.push(Cmd::Icon {
                    icon: Icon::Coin,
                    c: [right - bw(k, &money(farm.money_pence), 20.0) + 6.0 * k, cy],
                    size: 26.0 * k,
                });
            }
            None => {
                let label = "Visitor";
                let w = pill_w(k, label, false) + 10.0 * k;
                f.fixed.push(Cmd::Pill {
                    r: (right - w, cy - 13.0 * k, w, 26.0 * k),
                    text: label.into(),
                    fill: theme::rgb(92, 104, 108, 1.0),
                    ink: theme::INK,
                    mark: None,
                });
            }
        }
        // Tabs.
        for (i, tab) in Tab::ALL.into_iter().enumerate() {
            f.button(
                true,
                g.tabs[i],
                Hit::Tab(tab),
                tab.label(),
                Tone::Neutral,
                true,
                None,
                17.0 * k,
            );
        }
        if !view.invites.is_empty() {
            let r = g.tabs[2];
            f.fixed.push(Cmd::Badge {
                c: [r.0 + r.2 - 10.0 * k, r.1 + 6.0 * k],
                r: 10.0 * k,
                n: view.invites.len(),
            });
        }
        // Footer.
        f.button(
            true,
            g.close,
            Hit::Close,
            "Close",
            Tone::Neutral,
            true,
            None,
            20.0 * k,
        );
        f.with_icon(Icon::Home);
        if self.tab == Tab::MyFarm
            && let (Some(farm), Some(rank)) = (&view.my_farm, view.my_rank())
        {
            let lb = leave_block(rank, farm.members.len());
            f.button(
                true,
                g.leave,
                Hit::Leave,
                "Leave farm",
                Tone::Neutral,
                lb.is_none() && !busy,
                lb,
                19.0 * k,
            );
            f.with_icon(Icon::Power);
            if rank == Rank::Leader {
                let db = disband_block(rank, farm.homestead);
                f.button(
                    true,
                    g.disband,
                    Hit::Disband,
                    "Disband farm",
                    Tone::Neutral,
                    db.is_none() && !busy,
                    db,
                    19.0 * k,
                );
                f.with_icon(Icon::Warning);
            }
        }
        // Content.
        let c = g.content;
        let mut y = c.1 - self.scroll;
        let x = c.0;
        let w = c.2 - 16.0 * k;
        match (self.tab, &view.my_farm) {
            (Tab::MyFarm, Some(_)) => self.build_my_farm(&mut f, view, k, x, w, &mut y),
            (Tab::MyFarm, None) => self.build_visitor(&mut f, view, k, x, w, &mut y),
            (Tab::AllFarms, _) => self.build_all_farms(&mut f, view, k, x, w, &mut y),
            (Tab::Invites, _) => self.build_invites(&mut f, view, k, x, w, &mut y),
        }
        f.content_h = y + self.scroll - c.1;
        f
    }

    fn heading(f: &mut Frame, k: f32, x: f32, y: &mut f32, w: f32, text: &str, right: &str) {
        f.content.push(Cmd::Heading {
            x,
            cy: *y + 14.0 * k,
            w,
            text: text.into(),
            right: right.into(),
        });
        *y += 36.0 * k;
    }

    fn note(f: &mut Frame, k: f32, x: f32, y: &mut f32, w: f32, text: &str) {
        f.content.push(Cmd::Text {
            x: x + 6.0 * k,
            cy: *y + 14.0 * k,
            size: 16.0 * k,
            bold: false,
            text: text.into(),
            color: theme::MUTED,
            max_w: w - 12.0 * k,
        });
        *y += 34.0 * k;
    }

    fn build_my_farm(&self, f: &mut Frame, view: &FarmsView, k: f32, x: f32, w: f32, y: &mut f32) {
        let (Some(farm), Some(rank)) = (&view.my_farm, view.my_rank()) else {
            return;
        };
        let busy = view.pending;
        let leader = rank == Rank::Leader;
        // Summary card.
        let h = 172.0 * k;
        let top = *y;
        f.content.push(Cmd::Card((x, top, w, h)));
        let colour = theme::farm_colour(farm.colour);
        f.content.push(Cmd::Chip {
            r: (x + 18.0 * k, top + 18.0 * k, 72.0 * k, 72.0 * k),
            colour,
            letter: farm.name.chars().next().unwrap_or('F'),
        });
        let nx = x + 108.0 * k;
        if self.renaming {
            let fw = (w - 108.0 * k - 16.0 * k - 250.0 * k).clamp(160.0 * k, 400.0 * k);
            let fr = (nx, top + 14.0 * k, fw, 46.0 * k);
            let check = self.name_check(self.rename.text(), view, Some(&farm.name));
            let same = self.rename.text().trim().eq_ignore_ascii_case(&farm.name);
            f.content.push(Cmd::Field {
                which: FieldId::Rename,
                r: fr,
                invalid: !self.rename.text().is_empty() && !check.is_ok() && !same,
            });
            f.hotspot(fr, Hit::RenameField, FieldId::Rename, 22.0 * k);
            let ok = check.is_ok() && !same && !busy;
            let bx = fr.0 + fr.2 + 10.0 * k;
            f.button(
                false,
                (bx, fr.1, 104.0 * k, fr.3),
                Hit::RenameSave,
                "Save",
                Tone::Success,
                ok,
                Some("Pick a free name of 3–24 characters."),
                19.0 * k,
            );
            f.button(
                false,
                (bx + 114.0 * k, fr.1, 104.0 * k, fr.3),
                Hit::RenameCancel,
                "Cancel",
                Tone::Neutral,
                true,
                None,
                19.0 * k,
            );
        } else {
            f.content.push(Cmd::Text {
                x: nx,
                cy: top + 36.0 * k,
                size: 30.0 * k,
                bold: true,
                text: farm.name.clone(),
                color: theme::GOLD,
                max_w: w - 108.0 * k - if leader { 180.0 * k } else { 24.0 * k },
            });
            if leader {
                let rw = 172.0 * k;
                f.button(
                    false,
                    (x + w - 18.0 * k - rw, top + 16.0 * k, rw, 40.0 * k),
                    Hit::RenameStart,
                    "Rename",
                    Tone::Neutral,
                    !busy,
                    None,
                    18.0 * k,
                );
                f.with_icon(Icon::Pencil);
            }
        }
        // Rank / homestead / open-join pills.
        let (fill, ink) = rank_style(rank);
        let mut px = nx;
        let py = top + 66.0 * k;
        let rw = pill_w(k, rank.label(), rank == Rank::Leader);
        f.content.push(Cmd::Pill {
            r: (px, py, rw, 26.0 * k),
            text: rank.label().into(),
            fill,
            ink,
            mark: (rank == Rank::Leader).then_some(Icon::Crown),
        });
        px += rw + 8.0 * k;
        if farm.homestead {
            let t = "Homestead";
            let pw = pill_w(k, t, false);
            f.content.push(Cmd::Pill {
                r: (px, py, pw, 26.0 * k),
                text: t.into(),
                fill: theme::rgb(150, 112, 56, 1.0),
                ink: theme::WHITE,
                mark: None,
            });
            px += pw + 8.0 * k;
        }
        let (t, c) = if farm.open_join {
            ("Open to everyone", OPEN_GREEN)
        } else {
            ("Invite only", INVITE_ONLY)
        };
        let ow = pill_w(k, t, false);
        f.content.push(Cmd::Pill {
            r: (px, py, ow, 26.0 * k),
            text: t.into(),
            fill: c,
            ink: theme::WHITE,
            mark: None,
        });
        if leader && !self.renaming {
            let label = if farm.open_join {
                "Make invite only"
            } else {
                "Open to everyone"
            };
            let tw = bw(k, label, 17.0 * k).max(190.0 * k);
            f.button(
                false,
                (x + w - 18.0 * k - tw, top + 60.0 * k, tw, 38.0 * k),
                Hit::ToggleOpen,
                label,
                Tone::Neutral,
                !busy,
                None,
                17.0 * k,
            );
        }
        // Stat tiles.
        let gap = 12.0 * k;
        let tw = (w - 36.0 * k - gap * 2.0) / 3.0;
        let online = farm.members.iter().filter(|m| m.online).count();
        let stats: [(Icon, &str, String); 3] = [
            (Icon::Coin, "Farm money", money(farm.money_pence)),
            (
                Icon::Wheat,
                "Fields",
                format!("{} · {:.1} ha", farm.fields, farm.area_ha),
            ),
            (
                Icon::People,
                "Members",
                format!("{} · {} online", farm.members.len(), online),
            ),
        ];
        for (i, (icon, label, value)) in stats.into_iter().enumerate() {
            let r = (
                x + 18.0 * k + i as f32 * (tw + gap),
                top + 106.0 * k,
                tw,
                50.0 * k,
            );
            f.content.push(Cmd::Well(r));
            f.content.push(Cmd::Icon {
                icon,
                c: [r.0 + 26.0 * k, r.1 + r.3 * 0.5],
                size: 28.0 * k,
            });
            f.content.push(Cmd::Text {
                x: r.0 + 50.0 * k,
                cy: r.1 + 15.0 * k,
                size: 13.0 * k,
                bold: true,
                text: label.into(),
                color: theme::MUTED,
                max_w: r.2 - 58.0 * k,
            });
            f.content.push(Cmd::Text {
                x: r.0 + 50.0 * k,
                cy: r.1 + 34.0 * k,
                size: 18.0 * k,
                bold: true,
                text: value,
                color: theme::INK,
                max_w: r.2 - 58.0 * k,
            });
        }
        *y += h + 14.0 * k;

        // Members.
        Self::heading(
            f,
            k,
            x,
            y,
            w,
            "Members",
            &format!("{} total · leases per player", farm.members.len()),
        );
        let mut members: Vec<&MemberView> = farm.members.iter().collect();
        members.sort_by(|a, b| {
            b.rank
                .cmp(&a.rank)
                .then(b.online.cmp(&a.online))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        for m in members {
            let rh = 56.0 * k;
            let top = *y;
            let is_self = m.name.eq_ignore_ascii_case(&view.me);
            f.content.push(Cmd::Card((x, top, w, rh)));
            let cy = top + rh * 0.5;
            f.content.push(Cmd::Dot {
                c: [x + 22.0 * k, cy],
                r: 6.0 * k,
                color: if m.online {
                    theme::GOOD
                } else {
                    theme::rgb(96, 104, 106, 1.0)
                },
            });
            f.content.push(Cmd::Text {
                x: x + 40.0 * k,
                cy,
                size: 19.0 * k,
                bold: true,
                text: if is_self {
                    format!("{} (you)", m.name)
                } else {
                    m.name.clone()
                },
                color: if m.online { theme::INK } else { theme::MUTED },
                max_w: w * 0.30,
            });
            let (fill, ink) = rank_style(m.rank);
            let rpw = pill_w(k, m.rank.label(), m.rank == Rank::Leader).max(104.0 * k);
            f.content.push(Cmd::Pill {
                r: (x + w * 0.37, cy - 13.0 * k, rpw, 26.0 * k),
                text: m.rank.label().into(),
                fill,
                ink,
                mark: (m.rank == Rank::Leader).then_some(Icon::Crown),
            });
            let cap = m.rank.lease_cap();
            f.content.push(Cmd::Text {
                x: x + w * 0.37 + rpw + 16.0 * k,
                cy,
                size: 16.0 * k,
                bold: false,
                text: format!("Leases {}/{}", m.leases, cap),
                color: if m.leases >= cap {
                    theme::WARN
                } else {
                    theme::MUTED
                },
                max_w: 110.0 * k,
            });
            let acts = member_actions(rank, m.rank, is_self);
            let mut rx = x + w - 12.0 * k;
            let bh = 34.0 * k;
            let mut place = |f: &mut Frame, label: &str, hit: Hit, tone: Tone| {
                let bwid = bw(k, label, 16.0 * k);
                rx -= bwid;
                f.button(
                    false,
                    (rx, cy - bh * 0.5, bwid, bh),
                    hit,
                    label,
                    tone,
                    !busy,
                    None,
                    16.0 * k,
                );
                rx -= 8.0 * k;
            };
            if acts.kick {
                place(f, "Kick", Hit::Kick(m.name.clone()), Tone::Neutral);
            }
            if acts.make_leader {
                place(
                    f,
                    "Make Leader",
                    Hit::MakeLeader(m.name.clone()),
                    Tone::Neutral,
                );
            }
            if let Some(r) = acts.set_rank {
                let label = if r > m.rank { "Promote" } else { "Demote" };
                place(f, label, Hit::SetRank(m.name.clone(), r), Tone::Neutral);
            }
            *y += rh + 8.0 * k;
        }
        *y += 8.0 * k;

        // Invites.
        if !rank.can_invite() {
            Self::heading(f, k, x, y, w, "Invite players", "");
            Self::note(
                f,
                k,
                x,
                y,
                w,
                "Only Supervisors and the Leader can invite players.",
            );
            return;
        }
        let candidates: Vec<&OnlinePlayer> = view
            .online
            .iter()
            .filter(|p| {
                !p.name.eq_ignore_ascii_case(&view.me)
                    && !farm
                        .members
                        .iter()
                        .any(|m| m.name.eq_ignore_ascii_case(&p.name))
            })
            .collect();
        Self::heading(
            f,
            k,
            x,
            y,
            w,
            "Invite players",
            &format!("{} online", candidates.len()),
        );
        if candidates.is_empty() {
            Self::note(f, k, x, y, w, "No other players are online right now.");
        }
        for p in candidates {
            let rh = 48.0 * k;
            let top = *y;
            f.content.push(Cmd::Card((x, top, w, rh)));
            let cy = top + rh * 0.5;
            f.content.push(Cmd::Dot {
                c: [x + 22.0 * k, cy],
                r: 6.0 * k,
                color: theme::GOOD,
            });
            f.content.push(Cmd::Text {
                x: x + 40.0 * k,
                cy,
                size: 18.0 * k,
                bold: true,
                text: p.name.clone(),
                color: theme::INK,
                max_w: w * 0.34,
            });
            f.content.push(Cmd::Text {
                x: x + w * 0.40,
                cy,
                size: 15.0 * k,
                bold: false,
                text: match &p.farm {
                    Some(n) => format!("in {n}"),
                    None => "Visitor · no farm".into(),
                },
                color: theme::MUTED,
                max_w: w * 0.30,
            });
            let invited = farm
                .outgoing
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&p.name));
            let bwid = 110.0 * k;
            let r = (x + w - 12.0 * k - bwid, cy - 17.0 * k, bwid, 34.0 * k);
            if invited {
                f.content.push(Cmd::Pill {
                    r: (r.0, cy - 13.0 * k, bwid, 26.0 * k),
                    text: "Invited".into(),
                    fill: theme::rgb(70, 110, 150, 1.0),
                    ink: theme::WHITE,
                    mark: None,
                });
            } else {
                f.button(
                    false,
                    r,
                    Hit::InvitePlayer(p.name.clone()),
                    "Invite",
                    Tone::Primary,
                    !busy,
                    None,
                    17.0 * k,
                );
            }
            *y += rh + 8.0 * k;
        }
        if !farm.outgoing.is_empty() {
            *y += 8.0 * k;
            Self::heading(
                f,
                k,
                x,
                y,
                w,
                "Pending invites",
                &format!("{}", farm.outgoing.len()),
            );
            for name in &farm.outgoing {
                let rh = 46.0 * k;
                let top = *y;
                f.content.push(Cmd::Card((x, top, w, rh)));
                let cy = top + rh * 0.5;
                f.content.push(Cmd::Icon {
                    icon: Icon::Mail,
                    c: [x + 24.0 * k, cy],
                    size: 22.0 * k,
                });
                f.content.push(Cmd::Text {
                    x: x + 46.0 * k,
                    cy,
                    size: 18.0 * k,
                    bold: true,
                    text: name.clone(),
                    color: theme::INK,
                    max_w: w * 0.5,
                });
                let bwid = 110.0 * k;
                f.button(
                    false,
                    (x + w - 12.0 * k - bwid, cy - 17.0 * k, bwid, 34.0 * k),
                    Hit::CancelInvite(name.clone()),
                    "Cancel",
                    Tone::Neutral,
                    !busy,
                    None,
                    17.0 * k,
                );
                *y += rh + 8.0 * k;
            }
        }
    }

    fn build_visitor(&self, f: &mut Frame, view: &FarmsView, k: f32, x: f32, w: f32, y: &mut f32) {
        let busy = view.pending;
        // Hero.
        let h = 118.0 * k;
        f.content.push(Cmd::Card((x, *y, w, h)));
        f.content.push(Cmd::Icon {
            icon: Icon::People,
            c: [x + 56.0 * k, *y + h * 0.5],
            size: 64.0 * k,
        });
        f.content.push(Cmd::Text {
            x: x + 108.0 * k,
            cy: *y + 34.0 * k,
            size: 28.0 * k,
            bold: true,
            text: "You're visiting".into(),
            color: theme::GOLD,
            max_w: w - 130.0 * k,
        });
        f.content.push(Cmd::Para {
            x: x + 108.0 * k,
            top: *y + 58.0 * k,
            w: w - 130.0 * k,
            size: 17.0 * k,
            text: "Join a farm or create your own to buy land, drive machines and work the fields. Until then you can walk around and look.".into(),
            color: theme::INK,
        });
        *y += h + 14.0 * k;
        // Invitations banner.
        if !view.invites.is_empty() {
            let bh = 56.0 * k;
            f.content.push(Cmd::Card((x, *y, w, bh)));
            f.content.push(Cmd::Icon {
                icon: Icon::Mail,
                c: [x + 30.0 * k, *y + bh * 0.5],
                size: 28.0 * k,
            });
            let n = view.invites.len();
            f.content.push(Cmd::Text {
                x: x + 58.0 * k,
                cy: *y + bh * 0.5,
                size: 19.0 * k,
                bold: true,
                text: format!(
                    "You have {n} farm invitation{}",
                    if n == 1 { "" } else { "s" }
                ),
                color: theme::INK,
                max_w: w - 220.0 * k,
            });
            f.button(
                false,
                (
                    x + w - 12.0 * k - 130.0 * k,
                    *y + 10.0 * k,
                    130.0 * k,
                    36.0 * k,
                ),
                Hit::Goto(Tab::Invites),
                "View",
                Tone::Primary,
                true,
                None,
                18.0 * k,
            );
            *y += bh + 14.0 * k;
        }
        // Create.
        Self::heading(f, k, x, y, w, "Create your own farm", "");
        let ch = 188.0 * k;
        let top = *y;
        f.content.push(Cmd::Card((x, top, w, ch)));
        f.content.push(Cmd::Text {
            x: x + 20.0 * k,
            cy: top + 24.0 * k,
            size: 15.0 * k,
            bold: true,
            text: "Farm name".into(),
            color: theme::MUTED,
            max_w: w,
        });
        let fr = (x + 20.0 * k, top + 42.0 * k, w - 40.0 * k, 50.0 * k);
        let check = self.name_check(self.create.text(), view, None);
        f.content.push(Cmd::Field {
            which: FieldId::Create,
            r: fr,
            invalid: !self.create.text().is_empty() && !check.is_ok(),
        });
        f.hotspot(fr, Hit::CreateField, FieldId::Create, 22.0 * k);
        let typed = self.create.len();
        f.content.push(Cmd::TextRight {
            right: fr.0 + fr.2,
            cy: top + 24.0 * k,
            size: 14.0 * k,
            bold: true,
            text: format!("{typed}/{FARM_NAME_MAX}"),
            color: theme::MUTED,
        });
        let (icon, colour) = if check.is_ok() {
            (Icon::Check, theme::GOOD)
        } else if check == NameCheck::Empty {
            (Icon::Info, theme::MUTED)
        } else {
            (Icon::Warning, theme::WARN)
        };
        f.content.push(Cmd::Icon {
            icon,
            c: [x + 32.0 * k, top + 112.0 * k],
            size: 22.0 * k,
        });
        f.content.push(Cmd::Text {
            x: x + 50.0 * k,
            cy: top + 112.0 * k,
            size: 16.0 * k,
            bold: true,
            text: check.message(),
            color: colour,
            max_w: w - 100.0 * k,
        });
        f.content.push(Cmd::Text {
            x: x + 20.0 * k,
            cy: top + ch - 36.0 * k,
            size: 15.0 * k,
            bold: false,
            text: format!(
                "You become the Leader. A new farm starts with {}.",
                money(NEW_FARM_START_PENCE)
            ),
            color: theme::MUTED,
            max_w: w - 260.0 * k,
        });
        let bwid = 260.0 * k;
        f.button(
            false,
            (x + w - 20.0 * k - bwid, top + ch - 62.0 * k, bwid, 46.0 * k),
            Hit::Create,
            "Create farm",
            Tone::Primary,
            check.is_ok() && !busy,
            Some("Type a free farm name first."),
            20.0 * k,
        );
        f.with_icon(Icon::Plus);
        *y += ch + 14.0 * k;
        // Browse hint.
        let open = view.farms.iter().filter(|f| f.open_join).count();
        let bh = 56.0 * k;
        f.content.push(Cmd::Card((x, *y, w, bh)));
        f.content.push(Cmd::Icon {
            icon: Icon::Home,
            c: [x + 30.0 * k, *y + bh * 0.5],
            size: 28.0 * k,
        });
        f.content.push(Cmd::Text {
            x: x + 58.0 * k,
            cy: *y + bh * 0.5,
            size: 18.0 * k,
            bold: true,
            text: format!(
                "{} farm{} here · {open} open to join",
                view.farms.len(),
                if view.farms.len() == 1 { "" } else { "s" }
            ),
            color: theme::INK,
            max_w: w - 260.0 * k,
        });
        f.button(
            false,
            (
                x + w - 12.0 * k - 170.0 * k,
                *y + 10.0 * k,
                170.0 * k,
                36.0 * k,
            ),
            Hit::Goto(Tab::AllFarms),
            "Browse farms",
            Tone::Neutral,
            true,
            None,
            18.0 * k,
        );
        *y += bh + 14.0 * k;
    }

    fn build_all_farms(
        &self,
        f: &mut Frame,
        view: &FarmsView,
        k: f32,
        x: f32,
        w: f32,
        y: &mut f32,
    ) {
        let busy = view.pending;
        let mine = view.my_farm.as_ref().map(|m| m.id);
        Self::heading(
            f,
            k,
            x,
            y,
            w,
            "All farms",
            &format!("{} in this world", view.farms.len()),
        );
        if mine.is_some() {
            Self::note(f, k, x, y, w, "Leave your farm to join another one.");
        }
        let mut farms: Vec<&FarmCard> = view.farms.iter().collect();
        farms.sort_by(|a, b| {
            (Some(b.id) == mine)
                .cmp(&(Some(a.id) == mine))
                .then(b.members.cmp(&a.members))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        if farms.is_empty() {
            Self::note(f, k, x, y, w, "No farms yet. Create the first one!");
        }
        for farm in farms {
            let rh = 66.0 * k;
            let top = *y;
            f.content.push(Cmd::Card((x, top, w, rh)));
            let cy = top + rh * 0.5;
            f.content.push(Cmd::Chip {
                r: (x + 14.0 * k, cy - 22.0 * k, 44.0 * k, 44.0 * k),
                colour: theme::farm_colour(farm.colour),
                letter: farm.name.chars().next().unwrap_or('F'),
            });
            f.content.push(Cmd::Text {
                x: x + 70.0 * k,
                cy: cy - 11.0 * k,
                size: 20.0 * k,
                bold: true,
                text: farm.name.clone(),
                color: theme::INK,
                max_w: w * 0.36,
            });
            f.content.push(Cmd::Text {
                x: x + 70.0 * k,
                cy: cy + 13.0 * k,
                size: 15.0 * k,
                bold: false,
                text: format!(
                    "{} member{} · {} field{}",
                    farm.members,
                    if farm.members == 1 { "" } else { "s" },
                    farm.fields,
                    if farm.fields == 1 { "" } else { "s" }
                ),
                color: theme::MUTED,
                max_w: w * 0.36,
            });
            let invited = view.invites.iter().any(|i| i.farm == farm.id);
            let is_mine = Some(farm.id) == mine;
            // Right side: action first (right-most), then pills.
            let mut rx = x + w - 14.0 * k;
            let bwid = 120.0 * k;
            let bh = 36.0 * k;
            if is_mine {
                let t = "Your farm";
                let pw = pill_w(k, t, false) + 14.0 * k;
                rx -= pw;
                f.content.push(Cmd::Pill {
                    r: (rx, cy - 13.0 * k, pw, 26.0 * k),
                    text: t.into(),
                    fill: theme::rgb(236, 176, 48, 1.0),
                    ink: theme::rgb(40, 28, 4, 1.0),
                    mark: None,
                });
            } else if farm.open_join {
                rx -= bwid;
                f.button(
                    false,
                    (rx, cy - bh * 0.5, bwid, bh),
                    Hit::Join(farm.id),
                    "Join",
                    Tone::Primary,
                    mine.is_none() && !busy,
                    Some("Leave your current farm first."),
                    18.0 * k,
                );
            } else if invited {
                rx -= bwid;
                f.button(
                    false,
                    (rx, cy - bh * 0.5, bwid, bh),
                    Hit::Accept(farm.id),
                    "Accept invite",
                    Tone::Success,
                    mine.is_none() && !busy,
                    Some("Leave your current farm first."),
                    16.0 * k,
                );
            }
            rx -= 10.0 * k;
            let (t, c) = if farm.open_join {
                ("Open", OPEN_GREEN)
            } else {
                ("Invite only", INVITE_ONLY)
            };
            let pw = pill_w(k, t, false);
            rx -= pw;
            f.content.push(Cmd::Pill {
                r: (rx, cy - 13.0 * k, pw, 26.0 * k),
                text: t.into(),
                fill: c,
                ink: theme::WHITE,
                mark: None,
            });
            if farm.homestead {
                let t = "Homestead";
                let pw = pill_w(k, t, false);
                rx -= 8.0 * k + pw;
                f.content.push(Cmd::Pill {
                    r: (rx, cy - 13.0 * k, pw, 26.0 * k),
                    text: t.into(),
                    fill: theme::rgb(150, 112, 56, 1.0),
                    ink: theme::WHITE,
                    mark: None,
                });
            }
            *y += rh + 8.0 * k;
        }
    }

    fn build_invites(&self, f: &mut Frame, view: &FarmsView, k: f32, x: f32, w: f32, y: &mut f32) {
        let busy = view.pending;
        let free = view.my_farm.is_none();
        Self::heading(
            f,
            k,
            x,
            y,
            w,
            "Invitations",
            &format!("{} waiting", view.invites.len()),
        );
        if !free && !view.invites.is_empty() {
            Self::note(f, k, x, y, w, "Leave your farm to accept an invitation.");
        }
        if view.invites.is_empty() {
            let rh = 150.0 * k;
            f.content.push(Cmd::Card((x, *y, w, rh)));
            f.content.push(Cmd::Icon {
                icon: Icon::Mail,
                c: [x + w * 0.5, *y + 52.0 * k],
                size: 52.0 * k,
            });
            f.content.push(Cmd::Text {
                x: x + w * 0.5 - 150.0 * k,
                cy: *y + 104.0 * k,
                size: 19.0 * k,
                bold: true,
                text: "No invitations right now".into(),
                color: theme::MUTED,
                max_w: 300.0 * k,
            });
            *y += rh + 8.0 * k;
            return;
        }
        for inv in &view.invites {
            let rh = 70.0 * k;
            let top = *y;
            f.content.push(Cmd::Card((x, top, w, rh)));
            let cy = top + rh * 0.5;
            f.content.push(Cmd::Chip {
                r: (x + 14.0 * k, cy - 24.0 * k, 48.0 * k, 48.0 * k),
                colour: theme::farm_colour(inv.colour),
                letter: inv.farm_name.chars().next().unwrap_or('F'),
            });
            f.content.push(Cmd::Text {
                x: x + 76.0 * k,
                cy: cy - 12.0 * k,
                size: 21.0 * k,
                bold: true,
                text: inv.farm_name.clone(),
                color: theme::INK,
                max_w: w * 0.42,
            });
            f.content.push(Cmd::Text {
                x: x + 76.0 * k,
                cy: cy + 14.0 * k,
                size: 15.0 * k,
                bold: false,
                text: format!("Invited by {}", inv.from),
                color: theme::MUTED,
                max_w: w * 0.42,
            });
            let bh = 38.0 * k;
            let aw = 120.0 * k;
            let dw = 120.0 * k;
            let dx = x + w - 14.0 * k - dw;
            f.button(
                false,
                (dx, cy - bh * 0.5, dw, bh),
                Hit::Decline(inv.farm),
                "Decline",
                Tone::Neutral,
                !busy,
                None,
                18.0 * k,
            );
            f.button(
                false,
                (dx - 10.0 * k - aw, cy - bh * 0.5, aw, bh),
                Hit::Accept(inv.farm),
                "Accept",
                Tone::Success,
                free && !busy,
                Some("Leave your current farm first."),
                18.0 * k,
            );
            *y += rh + 8.0 * k;
        }
    }

    // --- tick ----------------------------------------------------------------------

    /// One frame of input. `view` is rebuilt by the session every tick.
    pub fn tick(
        &mut self,
        step: &StepContext<'_>,
        surface: (u32, u32),
        view: &FarmsView,
    ) -> FarmsOutcome {
        self.tick_input(step.input, step.dt, surface, view)
    }

    pub fn tick_input(
        &mut self,
        input: &InputState,
        dt: f32,
        surface: (u32, u32),
        view: &FarmsView,
    ) -> FarmsOutcome {
        if !self.open {
            return FarmsOutcome::None;
        }
        self.clock += dt;
        self.pressed = input.mouse_button_down(MouseButton::Left);
        if let Some(s) = &mut self.status {
            s.ttl -= dt;
            if s.ttl <= 0.0 {
                self.status = None;
            }
        }
        self.sync(view);
        let g = geo(surface);
        let cursor = input.cursor_position();
        let click = input.mouse_button_pressed(MouseButton::Left);
        let esc = input.key_pressed(KeyCode::Escape);
        let enter = input.key_pressed(KeyCode::Enter) || input.key_pressed(KeyCode::NumpadEnter);

        // Confirmation modal swallows everything.
        if self.confirm.is_some() {
            let (_, yes, no) = modal_geo(surface);
            self.hover = match cursor {
                Some((x, y)) if theme::in_rect(yes, x, y) => Hit::ConfirmYes,
                Some((x, y)) if theme::in_rect(no, x, y) => Hit::ConfirmNo,
                _ => Hit::None,
            };
            let swap = input.key_pressed(KeyCode::ArrowLeft)
                || input.key_pressed(KeyCode::ArrowRight)
                || input.key_pressed(KeyCode::Tab);
            let Some(c) = &mut self.confirm else {
                return FarmsOutcome::None;
            };
            if swap {
                c.on_cancel = !c.on_cancel;
            }
            let on_cancel = c.on_cancel;
            let yes_now = (click && self.hover == Hit::ConfirmYes) || (enter && !on_cancel);
            let no_now = esc || (click && self.hover == Hit::ConfirmNo) || (enter && on_cancel);
            if yes_now && !view.pending {
                let kind = c.kind.clone();
                self.confirm = None;
                return FarmsOutcome::Command(match kind {
                    ConfirmKind::Leave => Command::LeaveFarm,
                    ConfirmKind::Disband => Command::Disband,
                    ConfirmKind::Kick(player) => Command::Kick { player },
                    ConfirmKind::MakeLeader(player) => Command::TransferLeader { player },
                });
            }
            if no_now {
                self.confirm = None;
            }
            return FarmsOutcome::None;
        }

        // Text fields.
        let mut submit = None;
        if self.create.focused && self.create.tick(input, dt) == FieldEvent::Submit {
            submit = Some(Hit::Create);
        }
        if self.rename.focused && self.rename.tick(input, dt) == FieldEvent::Submit {
            submit = Some(Hit::RenameSave);
        }

        if esc {
            if self.renaming {
                self.renaming = false;
                self.rename.focused = false;
                return FarmsOutcome::None;
            }
            return FarmsOutcome::Close;
        }
        if input.key_pressed(KeyCode::Tab) {
            let shift = input.key_down(KeyCode::ShiftLeft) || input.key_down(KeyCode::ShiftRight);
            self.set_tab(self.tab.offset(if shift { -1 } else { 1 }));
            return FarmsOutcome::None;
        }

        // Scroll.
        let max_scroll = {
            let h = self.build(view, surface).content_h;
            (h - g.content.3).max(0.0)
        };
        let (_, wheel) = input.scroll_delta();
        if wheel != 0.0 {
            self.scroll -= wheel * 36.0 * g.k;
        }
        self.scroll = self.scroll.clamp(0.0, max_scroll);

        let frame = self.build(view, surface);
        self.hover = cursor.map_or(Hit::None, |(x, y)| Self::hit_at(&frame, &g, x, y));

        if let Some(h) = submit {
            return self.act(h, view);
        }
        if click {
            let hit = self.hover.clone();
            // Field clicks place the caret.
            if let Some((x, _)) = cursor
                && let Some(item) = frame
                    .items
                    .iter()
                    .find(|i| i.field.is_some() && i.hit == hit)
            {
                let shift =
                    input.key_down(KeyCode::ShiftLeft) || input.key_down(KeyCode::ShiftRight);
                let (fx, fw, fs) = (item.r.0, item.r.2, item.size);
                let pad = 12.0 * g.k;
                match item.field {
                    Some(FieldId::Create) => {
                        self.rename.focused = false;
                        self.create.click(x - fx - pad, fs, fw - pad * 2.0, shift);
                    }
                    Some(FieldId::Rename) => {
                        self.create.focused = false;
                        self.rename.click(x - fx - pad, fs, fw - pad * 2.0, shift);
                    }
                    None => {}
                }
                return FarmsOutcome::None;
            }
            self.create.focused = false;
            self.rename.focused = false;
            return self.act(hit, view);
        }
        FarmsOutcome::None
    }

    fn hit_at(frame: &Frame, g: &Geo, x: f32, y: f32) -> Hit {
        let in_content = theme::in_rect(g.content, x, y);
        for item in frame.items.iter().rev() {
            if (item.fixed || in_content) && theme::in_rect(item.r, x, y) {
                return item.hit.clone();
            }
        }
        Hit::None
    }

    fn item_enabled(frame: &Frame, hit: &Hit) -> bool {
        frame
            .items
            .iter()
            .find(|i| &i.hit == hit)
            .is_none_or(|i| i.enabled)
    }

    /// Performs what a click (or Enter in a field) means.
    fn act(&mut self, hit: Hit, view: &FarmsView) -> FarmsOutcome {
        let frame = self.build(view, (1920, 1080));
        // Buttons that exist but are disabled do nothing.
        if !matches!(hit, Hit::None) && !Self::item_enabled(&frame, &hit) {
            return FarmsOutcome::None;
        }
        // Items that don't exist in the current layout (Enter in a stale
        // field) are ignored.
        if !matches!(hit, Hit::None | Hit::Close) && !frame.items.iter().any(|i| i.hit == hit) {
            return FarmsOutcome::None;
        }
        match hit {
            Hit::None | Hit::CreateField | Hit::RenameField | Hit::ConfirmYes | Hit::ConfirmNo => {
                FarmsOutcome::None
            }
            Hit::Close => FarmsOutcome::Close,
            Hit::Tab(t) | Hit::Goto(t) => {
                self.set_tab(t);
                FarmsOutcome::None
            }
            Hit::Create => {
                let name = self.create.text().trim().to_string();
                if !self.name_check(&name, view, None).is_ok() {
                    return FarmsOutcome::None;
                }
                FarmsOutcome::Command(Command::CreateFarm { name })
            }
            Hit::RenameStart => {
                if let Some(f) = &view.my_farm {
                    self.rename.set_text(&f.name);
                    self.rename.select_all();
                    self.rename.focused = true;
                    self.renaming = true;
                }
                FarmsOutcome::None
            }
            Hit::RenameCancel => {
                self.renaming = false;
                self.rename.focused = false;
                FarmsOutcome::None
            }
            Hit::RenameSave => {
                let name = self.rename.text().trim().to_string();
                let own = view.my_farm.as_ref().map(|f| f.name.clone());
                if own.as_deref() == Some(name.as_str()) {
                    self.renaming = false;
                    self.rename.focused = false;
                    return FarmsOutcome::None;
                }
                if !self.name_check(&name, view, own.as_deref()).is_ok() {
                    return FarmsOutcome::None;
                }
                self.renaming = false;
                self.rename.focused = false;
                FarmsOutcome::Command(Command::RenameFarm { name })
            }
            Hit::ToggleOpen => {
                let open = view.my_farm.as_ref().is_some_and(|f| f.open_join);
                FarmsOutcome::Command(Command::SetOpenJoin(!open))
            }
            Hit::Join(id) => FarmsOutcome::Command(Command::JoinFarm(id)),
            Hit::Accept(id) => FarmsOutcome::Command(Command::AcceptInvite(id)),
            Hit::Decline(id) => FarmsOutcome::Command(Command::DeclineInvite(id)),
            Hit::SetRank(player, rank) => FarmsOutcome::Command(Command::SetRank { player, rank }),
            Hit::InvitePlayer(player) => FarmsOutcome::Command(Command::Invite { player }),
            Hit::CancelInvite(player) => FarmsOutcome::Command(Command::CancelInvite { player }),
            Hit::MakeLeader(p) => {
                self.ask(ConfirmKind::MakeLeader(p));
                FarmsOutcome::None
            }
            Hit::Kick(p) => {
                self.ask(ConfirmKind::Kick(p));
                FarmsOutcome::None
            }
            Hit::Leave => {
                self.ask(ConfirmKind::Leave);
                FarmsOutcome::None
            }
            Hit::Disband => {
                self.ask(ConfirmKind::Disband);
                FarmsOutcome::None
            }
        }
    }

    fn ask(&mut self, kind: ConfirmKind) {
        self.confirm = Some(Confirm {
            kind,
            on_cancel: true,
        });
    }

    // --- drawing -------------------------------------------------------------------

    fn draw_cmd(&self, ui: &mut UiDraw, frame: &Frame, cmd: &Cmd, k: f32, time: f32) {
        match cmd {
            Cmd::Card(r) => draw_card(ui, *r, k),
            Cmd::Well(r) => {
                ui.rounded_rect(r.0, r.1, r.2, r.3, 9.0 * k, theme::WELL);
                theme::rounded_border(ui, *r, 9.0 * k, 1.0, theme::rgb(120, 140, 140, 0.25));
            }
            Cmd::Chip { r, colour, letter } => draw_chip(ui, *r, *colour, *letter, k),
            Cmd::Text {
                x,
                cy,
                size,
                bold,
                text,
                color,
                max_w,
            } => {
                let t = theme::fit(ui, *bold, *size, text, *max_w);
                theme::text_left(ui, *bold, *size, *x, *cy, &t, *color);
            }
            Cmd::TextRight {
                right,
                cy,
                size,
                bold,
                text,
                color,
            } => theme::text_right(ui, *bold, *size, *right, *cy, text, *color),
            Cmd::Pill {
                r,
                text,
                fill,
                ink,
                mark,
            } => {
                theme::pill(ui, *r, 13.5 * k, "", *fill, *ink);
                let inset = if mark.is_some() { r.3 * 0.9 } else { 0.0 };
                if let Some(m) = mark {
                    theme::icon(ui, *m, [r.0 + r.3 * 0.62, r.1 + r.3 * 0.5], r.3 * 0.78);
                }
                let t = theme::fit(ui, true, 13.5 * k, text, r.2 - inset - r.3 * 0.4);
                theme::text_center(
                    ui,
                    true,
                    13.5 * k,
                    [r.0 + inset + (r.2 - inset) * 0.5, r.1 + r.3 * 0.5],
                    &t,
                    *ink,
                );
            }
            Cmd::Dot { c, r, color } => {
                ui.arc(
                    *c,
                    0.0,
                    *r + 2.0,
                    0.0,
                    std::f32::consts::TAU,
                    16,
                    [0.0, 0.0, 0.0, 0.5],
                );
                ui.arc(*c, 0.0, *r, 0.0, std::f32::consts::TAU, 16, *color);
            }
            Cmd::Icon { icon, c, size } => theme::icon(ui, *icon, *c, *size),
            Cmd::Heading {
                x,
                cy,
                w,
                text,
                right,
            } => {
                theme::text_left(ui, true, 19.0 * k, *x + 4.0 * k, *cy, text, theme::GOLD);
                if !right.is_empty() {
                    theme::text_right(
                        ui,
                        false,
                        15.0 * k,
                        *x + *w - 4.0 * k,
                        *cy,
                        right,
                        theme::MUTED,
                    );
                }
                ui.rect(
                    *x,
                    *cy + 14.0 * k,
                    *w,
                    1.0,
                    theme::fade(theme::rgb(190, 158, 92, 1.0), 0.45),
                );
            }
            Cmd::Para {
                x,
                top,
                w,
                size,
                text,
                color,
            } => {
                let lines = theme::wrap(ui, false, *size, text, *w);
                for (i, l) in lines.iter().enumerate().take(3) {
                    theme::text_left(
                        ui,
                        false,
                        *size,
                        *x,
                        *top + *size * 0.7 + i as f32 * *size * 1.3,
                        l,
                        *color,
                    );
                }
            }
            Cmd::Field { which, r, invalid } => {
                let (field, ph) = match which {
                    FieldId::Create => (&self.create, "Enter a farm name"),
                    FieldId::Rename => (&self.rename, "New farm name"),
                };
                let border = invalid.then_some(theme::BAD);
                field.draw(ui, *r, k, 22.0 * k, ph, time, border);
            }
            Cmd::Button(i) => {
                let item = &frame.items[*i];
                if let Hit::Tab(t) = item.hit {
                    theme::tab(
                        ui,
                        item.r,
                        k,
                        &item.label,
                        t == self.tab,
                        self.hover == item.hit,
                    );
                    return;
                }
                let state = State {
                    selected: false,
                    hover: self.hover == item.hit && self.confirm.is_none(),
                    pressed: self.pressed,
                };
                theme::button_tone(
                    ui,
                    item.r,
                    k,
                    item.icon,
                    &item.label,
                    item.size,
                    state,
                    item.enabled,
                    item.tone,
                );
            }
            Cmd::Badge { c, r, n } => {
                ui.arc(
                    *c,
                    0.0,
                    *r + 2.0,
                    0.0,
                    std::f32::consts::TAU,
                    20,
                    [0.0, 0.0, 0.0, 0.5],
                );
                ui.arc(*c, 0.0, *r, 0.0, std::f32::consts::TAU, 20, theme::BAD);
                theme::text_center(
                    ui,
                    true,
                    *r * 1.25,
                    *c,
                    &n.min(&99).to_string(),
                    theme::WHITE,
                );
            }
        }
    }

    fn draw(&self, ui: &mut UiDraw, surface: (u32, u32), view: &FarmsView, time: f32) {
        let g = geo(surface);
        let k = g.k;
        let frame = self.build(view, surface);
        theme::scrim(ui, surface, 0.5);
        theme::glass(ui, g.panel, k);
        theme::header(ui, g.panel, k, HEAD_H * k * 0.92, Icon::People, "Farms");
        let (px, _, pw, _) = g.panel;
        for cmd in &frame.fixed {
            self.draw_cmd(ui, &frame, cmd, k, time);
        }
        // Scrolling area.
        ui.begin_clip(g.content);
        for cmd in &frame.content {
            self.draw_cmd(ui, &frame, cmd, k, time);
        }
        ui.clear_clip();
        // Scrollbar.
        let max = (frame.content_h - g.content.3).max(0.0);
        if max > 0.0 {
            let (cx, cy, cw, ch) = g.content;
            let track = (cx + cw - 6.0 * k, cy + 4.0, 4.0 * k, ch - 8.0);
            ui.rounded_rect(track.0, track.1, track.2, track.3, 2.0 * k, theme::WELL);
            let th = (track.3 * ch / frame.content_h).max(24.0 * k);
            let ty = track.1 + (track.3 - th) * (self.scroll / max);
            ui.rounded_rect(
                track.0,
                ty,
                track.2,
                th,
                2.0 * k,
                theme::fade(theme::GOLD, 0.8),
            );
        }
        // Footer rule + status line.
        ui.rect(
            px + SIDE_PAD * k,
            g.footer_y,
            pw - SIDE_PAD * k * 2.0,
            1.0,
            theme::fade(theme::rgb(190, 158, 92, 1.0), 0.45),
        );
        let hover_reason = frame
            .items
            .iter()
            .find(|i| i.hit == self.hover && !i.enabled)
            .and_then(|i| i.reason);
        let sy = g.footer_y + 17.0 * k;
        let max_w = pw - SIDE_PAD * k * 2.0 - 32.0 * k;
        if let Some(reason) = hover_reason {
            theme::icon(ui, Icon::Info, [px + SIDE_PAD * k + 10.0 * k, sy], 20.0 * k);
            let t = theme::fit(ui, true, 16.0 * k, reason, max_w);
            theme::text_left(
                ui,
                true,
                16.0 * k,
                px + SIDE_PAD * k + 28.0 * k,
                sy,
                &t,
                theme::WARN,
            );
        } else if view.pending {
            theme::spinner(
                ui,
                [px + SIDE_PAD * k + 10.0 * k, sy],
                9.0 * k,
                time,
                theme::GOLD,
            );
            theme::text_left(
                ui,
                true,
                16.0 * k,
                px + SIDE_PAD * k + 28.0 * k,
                sy,
                "Waiting for the host…",
                theme::MUTED,
            );
        } else if let Some(s) = &self.status {
            let fade = (s.ttl / 1.0).clamp(0.0, 1.0);
            let (icon, color) = if s.ok {
                (Icon::Check, theme::GOOD)
            } else {
                (Icon::Warning, theme::WARN)
            };
            let was = ui.opacity();
            ui.set_opacity(was * fade);
            theme::icon(ui, icon, [px + SIDE_PAD * k + 10.0 * k, sy], 20.0 * k);
            let t = theme::fit(ui, true, 16.0 * k, &s.text, max_w);
            theme::text_left(
                ui,
                true,
                16.0 * k,
                px + SIDE_PAD * k + 28.0 * k,
                sy,
                &t,
                color,
            );
            ui.set_opacity(was);
        } else {
            theme::text_left(
                ui,
                false,
                14.0 * k,
                px + SIDE_PAD * k,
                sy,
                "Tab switches pages · Esc closes",
                theme::fade(theme::MUTED, 0.8),
            );
        }
        // The footer buttons were pushed in `fixed`; the confirm modal goes
        // last, inside a full-screen clip region so it paints after the
        // scrolling list (clip passes draw after the normal pass).
        if let Some(c) = &self.confirm {
            ui.begin_clip((0.0, 0.0, surface.0 as f32, surface.1 as f32));
            self.draw_confirm(ui, surface, view, c);
            ui.clear_clip();
        }
    }

    fn draw_confirm(&self, ui: &mut UiDraw, surface: (u32, u32), view: &FarmsView, c: &Confirm) {
        let k = theme::menu_k(surface);
        theme::scrim(ui, surface, 0.62);
        let (panel, yes, no) = modal_geo(surface);
        let (x, y, w, _) = panel;
        theme::panel(ui, panel, k);
        theme::accent(ui, panel, k, theme::BAD);
        let cx = x + w * 0.5;
        theme::icon(ui, Icon::Warning, [cx, y + 52.0 * k], 52.0 * k);
        let farm = view
            .my_farm
            .as_ref()
            .map_or("your farm", |f| f.name.as_str());
        let (title, body) = match &c.kind {
            ConfirmKind::Leave => (
                format!("Leave {farm}?"),
                "You lose access to its land, machines and money until you are invited back."
                    .to_string(),
            ),
            ConfirmKind::Disband => (
                format!("Disband {farm}?"),
                "Every member becomes a visitor and its land is released. This can not be undone!"
                    .to_string(),
            ),
            ConfirmKind::Kick(p) => (
                format!("Kick {p}?"),
                format!("{p} loses access to {farm} at once."),
            ),
            ConfirmKind::MakeLeader(p) => (
                format!("Make {p} the Leader?"),
                "You become a Supervisor. Only the new Leader can undo this.".to_string(),
            ),
        };
        let title = theme::fit(ui, true, 24.0 * k, &title, w - 64.0 * k);
        theme::text_center(ui, true, 24.0 * k, [cx, y + 106.0 * k], &title, theme::INK);
        let lines = theme::wrap(ui, false, 18.0 * k, &body, w - 72.0 * k);
        for (i, line) in lines.iter().take(3).enumerate() {
            theme::text_center(
                ui,
                false,
                18.0 * k,
                [cx, y + 142.0 * k + i as f32 * 25.0 * k],
                line,
                theme::MUTED,
            );
        }
        let st = |hit: Hit, focus: bool| State {
            selected: focus,
            hover: self.hover == hit,
            pressed: self.pressed,
        };
        theme::button_tone(
            ui,
            yes,
            k,
            None,
            "Confirm",
            20.0 * k,
            st(Hit::ConfirmYes, !c.on_cancel),
            !view.pending,
            Tone::Danger,
        );
        theme::button_tone(
            ui,
            no,
            k,
            None,
            "Cancel",
            20.0 * k,
            st(Hit::ConfirmNo, c.on_cancel),
            true,
            Tone::Success,
        );
    }
}

/// Draws the Farms panel (nothing when closed).
pub fn draw_farms(
    ui: &mut UiDraw,
    width: u32,
    height: u32,
    farms: &FarmsUi,
    view: &FarmsView,
    time: f32,
) {
    if !farms.open {
        return;
    }
    farms.draw(ui, (width, height), view, time);
}

fn draw_card(ui: &mut UiDraw, r: Rect, k: f32) {
    let (x, y, w, h) = r;
    let radius = 10.0 * k;
    ui.rounded_rect(x, y + 3.0, w, h, radius, [0.0, 0.0, 0.0, 0.28]);
    ui.rounded_rect(x, y, w, h, radius, theme::rgb(120, 140, 140, 0.35));
    ui.rounded_gradient(
        (x + 1.5, y + 1.5, w - 3.0, h - 3.0),
        radius - 1.5,
        theme::rgb(34, 44, 48, 0.96),
        theme::rgb(20, 28, 32, 0.96),
    );
}

fn draw_chip(ui: &mut UiDraw, r: Rect, colour: Color, letter: char, k: f32) {
    let (x, y, w, h) = r;
    let radius = (w * 0.22).max(6.0 * k);
    ui.rounded_rect(x, y + 2.0, w, h, radius, [0.0, 0.0, 0.0, 0.35]);
    ui.rounded_rect(x, y, w, h, radius, theme::rgb(255, 255, 255, 0.55));
    let dark = [colour[0] * 0.45, colour[1] * 0.45, colour[2] * 0.45, 1.0];
    ui.rounded_gradient(
        (x + 2.0, y + 2.0, w - 4.0, h - 4.0),
        radius - 2.0,
        colour,
        dark,
    );
    ui.rect(
        x + radius,
        y + 3.0,
        w - radius * 2.0,
        1.0,
        [1.0, 1.0, 1.0, 0.3],
    );
    let ch = letter.to_uppercase().next().unwrap_or('F').to_string();
    theme::text_center(
        ui,
        true,
        h * 0.52,
        [x + w * 0.5, y + h * 0.5 + 1.0],
        &ch,
        theme::WHITE,
    );
}

// --- demo data (screenshots) ------------------------------------------------------

fn member(name: &str, rank: Rank, online: bool, leases: u32) -> MemberView {
    MemberView {
        name: name.into(),
        rank,
        online,
        leases,
    }
}

fn demo_farms() -> Vec<FarmCard> {
    vec![
        FarmCard {
            id: 1,
            name: "Hollowbrook Farm".into(),
            colour: 0,
            members: 4,
            fields: 6,
            open_join: false,
            homestead: true,
        },
        FarmCard {
            id: 2,
            name: "Riverbend Growers".into(),
            colour: 1,
            members: 3,
            fields: 2,
            open_join: true,
            homestead: false,
        },
        FarmCard {
            id: 3,
            name: "Old Mill & Sons".into(),
            colour: 2,
            members: 2,
            fields: 1,
            open_join: false,
            homestead: false,
        },
        FarmCard {
            id: 4,
            name: "Sunny Acres".into(),
            colour: 7,
            members: 1,
            fields: 0,
            open_join: true,
            homestead: false,
        },
    ]
}

/// Demo: a visitor with two invitations.
pub fn demo_visitor() -> FarmsView {
    FarmsView {
        me: "Wanderer".into(),
        is_host: false,
        my_farm: None,
        farms: demo_farms(),
        invites: vec![
            InviteView {
                farm: 3,
                farm_name: "Old Mill & Sons".into(),
                colour: 2,
                from: "MillerJo".into(),
            },
            InviteView {
                farm: 1,
                farm_name: "Hollowbrook Farm".into(),
                colour: 0,
                from: "Marta".into(),
            },
        ],
        online: Vec::new(),
        pending: false,
    }
}

/// Demo: I lead the homestead.
pub fn demo_leader() -> FarmsView {
    FarmsView {
        me: "Marta".into(),
        is_host: true,
        my_farm: Some(MyFarmView {
            id: 1,
            name: "Hollowbrook Farm".into(),
            colour: 0,
            money_pence: 1_284_050,
            fields: 6,
            area_ha: 14.3,
            open_join: false,
            homestead: true,
            members: vec![
                member("Marta", Rank::Leader, true, 3),
                member("Tobias", Rank::Supervisor, true, 12),
                member("Linnea", Rank::Member, true, 5),
                member("Dag", Rank::Member, false, 1),
            ],
            outgoing: vec!["Wanderer".into()],
        }),
        farms: demo_farms(),
        invites: Vec::new(),
        online: vec![
            OnlinePlayer {
                name: "Marta".into(),
                farm: Some("Hollowbrook Farm".into()),
            },
            OnlinePlayer {
                name: "Tobias".into(),
                farm: Some("Hollowbrook Farm".into()),
            },
            OnlinePlayer {
                name: "Linnea".into(),
                farm: Some("Hollowbrook Farm".into()),
            },
            OnlinePlayer {
                name: "Wanderer".into(),
                farm: None,
            },
            OnlinePlayer {
                name: "MillerJo".into(),
                farm: Some("Old Mill & Sons".into()),
            },
            OnlinePlayer {
                name: "Fenna".into(),
                farm: None,
            },
        ],
        pending: false,
    }
}

#[allow(dead_code)] // used by tests / screenshots
/// Demo: the same farm seen by a Member.
pub fn demo_member() -> FarmsView {
    let mut v = demo_leader();
    v.me = "Linnea".into();
    v.is_host = false;
    v
}

// --- tests -------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_engine::input::InputCollector;

    const S: (u32, u32) = (1600, 900);

    fn click_at(at: (f32, f32)) -> InputState {
        let mut c = InputCollector::default();
        c.cursor_moved(at.0, at.1);
        c.mouse_button(MouseButton::Left, true);
        c.take_tick()
    }

    fn key(k: KeyCode) -> InputState {
        let mut c = InputCollector::default();
        c.key(k, true);
        c.take_tick()
    }

    fn open_ui() -> FarmsUi {
        let mut u = FarmsUi::new();
        u.open();
        u
    }

    fn centre(r: Rect) -> (f32, f32) {
        (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5)
    }

    fn find(ui: &FarmsUi, view: &FarmsView, hit: Hit) -> Option<Item> {
        ui.build(view, S).items.into_iter().find(|i| i.hit == hit)
    }

    fn click_item(ui: &mut FarmsUi, view: &FarmsView, hit: Hit) -> FarmsOutcome {
        let item = find(ui, view, hit.clone()).expect("item exists");
        ui.tick_input(&click_at(centre(item.r)), 0.016, S, view)
    }

    #[test]
    fn member_actions_follow_rank() {
        let l = member_actions(Rank::Leader, Rank::Member, false);
        assert_eq!(l.set_rank, Some(Rank::Supervisor));
        assert!(l.make_leader && l.kick);
        let l = member_actions(Rank::Leader, Rank::Supervisor, false);
        assert_eq!(l.set_rank, Some(Rank::Member));
        assert_eq!(
            member_actions(Rank::Leader, Rank::Leader, true),
            MemberActions::default()
        );
        let s = member_actions(Rank::Supervisor, Rank::Member, false);
        assert!(s.kick && !s.make_leader && s.set_rank.is_none());
        assert_eq!(
            member_actions(Rank::Supervisor, Rank::Supervisor, false),
            MemberActions::default()
        );
        assert_eq!(
            member_actions(Rank::Supervisor, Rank::Leader, false),
            MemberActions::default()
        );
        assert_eq!(
            member_actions(Rank::Member, Rank::Member, false),
            MemberActions::default()
        );
    }

    #[test]
    fn leave_and_disband_rules() {
        assert!(leave_block(Rank::Leader, 3).is_some());
        assert!(leave_block(Rank::Leader, 1).is_none());
        assert!(leave_block(Rank::Member, 3).is_none());
        assert!(disband_block(Rank::Supervisor, false).is_some());
        assert!(disband_block(Rank::Leader, true).is_some());
        assert!(disband_block(Rank::Leader, false).is_none());
    }

    #[test]
    fn farm_names_validate_live() {
        let taken = |n: &str| n == "taken farm";
        assert_eq!(check_farm_name("", taken), NameCheck::Empty);
        assert_eq!(check_farm_name("  ", taken), NameCheck::Empty);
        assert_eq!(check_farm_name("ab", taken), NameCheck::TooShort);
        assert_eq!(check_farm_name("abc", taken), NameCheck::Ok);
        assert_eq!(check_farm_name(&"x".repeat(24), taken), NameCheck::Ok);
        assert_eq!(check_farm_name(&"x".repeat(25), taken), NameCheck::TooLong);
        assert_eq!(check_farm_name("bad/name", taken), NameCheck::BadChars);
        assert_eq!(check_farm_name("Taken Farm", taken), NameCheck::Taken);
        assert_eq!(check_farm_name("O'Neil & Co.-1", taken), NameCheck::Ok);
        assert_eq!(filter_farm_name('!'), None);
    }

    #[test]
    fn money_groups_thousands() {
        assert_eq!(money(1_000_000), "£10,000");
        assert_eq!(money(1_284_050), "£12,840.50");
        assert_eq!(money(0), "£0");
    }

    #[test]
    fn visitor_cannot_create_until_the_name_is_valid() {
        let view = demo_visitor();
        let mut ui = open_ui();
        let create = find(&ui, &view, Hit::Create).unwrap();
        assert!(!create.enabled);
        assert_eq!(click_item(&mut ui, &view, Hit::Create), FarmsOutcome::None);
        ui.create.set_text("Fresh Start");
        assert!(find(&ui, &view, Hit::Create).unwrap().enabled);
        assert_eq!(
            click_item(&mut ui, &view, Hit::Create),
            FarmsOutcome::Command(Command::CreateFarm {
                name: "Fresh Start".into()
            })
        );
        // A taken name (any case) stays disabled.
        ui.create.set_text("riverbend growers");
        assert!(!find(&ui, &view, Hit::Create).unwrap().enabled);
    }

    #[test]
    fn enter_in_the_create_field_submits() {
        let view = demo_visitor();
        let mut ui = open_ui();
        ui.create.set_text("Quick Farm");
        ui.create.focused = true;
        let out = ui.tick_input(&key(KeyCode::Enter), 0.016, S, &view);
        assert_eq!(
            out,
            FarmsOutcome::Command(Command::CreateFarm {
                name: "Quick Farm".into()
            })
        );
    }

    #[test]
    fn visitor_joins_open_farms_and_answers_invites() {
        let view = demo_visitor();
        let mut ui = open_ui();
        ui.set_tab(Tab::AllFarms);
        assert_eq!(
            click_item(&mut ui, &view, Hit::Join(2)),
            FarmsOutcome::Command(Command::JoinFarm(2))
        );
        // Invite-only farm 3 has an invite: one-click accept; farm 1 too.
        assert_eq!(
            click_item(&mut ui, &view, Hit::Accept(3)),
            FarmsOutcome::Command(Command::AcceptInvite(3))
        );
        ui.set_tab(Tab::Invites);
        assert_eq!(
            click_item(&mut ui, &view, Hit::Decline(1)),
            FarmsOutcome::Command(Command::DeclineInvite(1))
        );
        assert_eq!(
            click_item(&mut ui, &view, Hit::Accept(1)),
            FarmsOutcome::Command(Command::AcceptInvite(1))
        );
    }

    #[test]
    fn members_in_a_farm_cannot_join_or_accept() {
        let view = demo_leader();
        let mut ui = open_ui();
        ui.set_tab(Tab::AllFarms);
        assert!(!find(&ui, &view, Hit::Join(2)).unwrap().enabled);
        assert_eq!(click_item(&mut ui, &view, Hit::Join(2)), FarmsOutcome::None);
    }

    #[test]
    fn pending_disables_every_action_but_close() {
        let mut view = demo_leader();
        view.pending = true;
        let ui = open_ui();
        let frame = ui.build(&view, S);
        for i in &frame.items {
            match i.hit {
                Hit::Close | Hit::Tab(_) => assert!(i.enabled),
                _ if i.field.is_some() => {}
                _ => assert!(!i.enabled, "{:?} must be disabled while pending", i.hit),
            }
        }
    }

    #[test]
    fn leader_sees_manage_buttons_member_sees_none() {
        let ui = open_ui();
        let leader = demo_leader();
        let frame = ui.build(&leader, S);
        let has = |f: &Frame, h: &dyn Fn(&Hit) -> bool| f.items.iter().any(|i| h(&i.hit));
        assert!(has(&frame, &|h| matches!(h, Hit::Kick(n) if n == "Dag")));
        assert!(has(
            &frame,
            &|h| matches!(h, Hit::SetRank(n, Rank::Member) if n == "Tobias")
        ));
        assert!(has(
            &frame,
            &|h| matches!(h, Hit::SetRank(n, Rank::Supervisor) if n == "Linnea")
        ));
        assert!(has(&frame, &|h| matches!(h, Hit::MakeLeader(_))));
        assert!(!has(&frame, &|h| matches!(h, Hit::Kick(n) if n == "Marta")));
        assert!(has(&frame, &|h| matches!(
            h,
            Hit::RenameStart | Hit::ToggleOpen
        )));
        // Invite section lists online non-members; invited ones get no button.
        assert!(has(
            &frame,
            &|h| matches!(h, Hit::InvitePlayer(n) if n == "Fenna")
        ));
        assert!(!has(
            &frame,
            &|h| matches!(h, Hit::InvitePlayer(n) if n == "Wanderer")
        ));
        assert!(has(
            &frame,
            &|h| matches!(h, Hit::CancelInvite(n) if n == "Wanderer")
        ));

        let member = demo_member();
        let frame = ui.build(&member, S);
        assert!(!has(&frame, &|h| matches!(
            h,
            Hit::Kick(_)
                | Hit::SetRank(..)
                | Hit::MakeLeader(_)
                | Hit::RenameStart
                | Hit::ToggleOpen
                | Hit::InvitePlayer(_)
                | Hit::CancelInvite(_)
                | Hit::Disband
        )));
        assert!(has(&frame, &|h| matches!(h, Hit::Leave)));
    }

    #[test]
    fn supervisor_kicks_members_only() {
        let mut view = demo_leader();
        view.me = "Tobias".into();
        view.is_host = false;
        let ui = open_ui();
        let frame = ui.build(&view, S);
        let kicks: Vec<String> = frame
            .items
            .iter()
            .filter_map(|i| match &i.hit {
                Hit::Kick(n) => Some(n.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(kicks, vec!["Linnea".to_string(), "Dag".to_string()]);
        // Supervisors can invite but not promote.
        assert!(
            frame
                .items
                .iter()
                .any(|i| matches!(i.hit, Hit::InvitePlayer(_)))
        );
        assert!(
            !frame
                .items
                .iter()
                .any(|i| matches!(i.hit, Hit::SetRank(..)))
        );
    }

    #[test]
    fn disband_is_blocked_on_the_homestead() {
        let view = demo_leader();
        let ui = open_ui();
        let d = find(&ui, &view, Hit::Disband).unwrap();
        assert!(!d.enabled && d.reason.is_some());
        let mut other = view.clone();
        if let Some(f) = &mut other.my_farm {
            f.homestead = false;
        }
        assert!(find(&ui, &other, Hit::Disband).unwrap().enabled);
        // A Leader with others cannot just leave.
        assert!(!find(&ui, &view, Hit::Leave).unwrap().enabled);
    }

    #[test]
    fn leave_needs_a_confirmation() {
        let view = demo_member();
        let mut ui = open_ui();
        assert_eq!(click_item(&mut ui, &view, Hit::Leave), FarmsOutcome::None);
        assert!(ui.confirm_open());
        // Enter on the default (Cancel) does nothing but close the modal.
        assert_eq!(
            ui.tick_input(&key(KeyCode::Enter), 0.016, S, &view),
            FarmsOutcome::None
        );
        assert!(!ui.confirm_open());
        // Confirm button sends the command.
        click_item(&mut ui, &view, Hit::Leave);
        let (_, yes, _) = modal_geo(S);
        assert_eq!(
            ui.tick_input(&click_at(centre(yes)), 0.016, S, &view),
            FarmsOutcome::Command(Command::LeaveFarm)
        );
        assert!(!ui.confirm_open());
    }

    #[test]
    fn kick_and_leader_transfer_confirm_then_send() {
        let view = demo_leader();
        let mut ui = open_ui();
        click_item(&mut ui, &view, Hit::Kick("Dag".into()));
        assert!(ui.confirm_open());
        let (_, yes, _) = modal_geo(S);
        assert_eq!(
            ui.tick_input(&click_at(centre(yes)), 0.016, S, &view),
            FarmsOutcome::Command(Command::Kick {
                player: "Dag".into()
            })
        );
        click_item(&mut ui, &view, Hit::MakeLeader("Tobias".into()));
        assert_eq!(
            ui.tick_input(&click_at(centre(yes)), 0.016, S, &view),
            FarmsOutcome::Command(Command::TransferLeader {
                player: "Tobias".into()
            })
        );
    }

    #[test]
    fn escape_closes_the_modal_first_then_the_panel() {
        let view = demo_member();
        let mut ui = open_ui();
        click_item(&mut ui, &view, Hit::Leave);
        assert_eq!(
            ui.tick_input(&key(KeyCode::Escape), 0.016, S, &view),
            FarmsOutcome::None
        );
        assert!(!ui.confirm_open());
        assert_eq!(
            ui.tick_input(&key(KeyCode::Escape), 0.016, S, &view),
            FarmsOutcome::Close
        );
    }

    #[test]
    fn tab_key_cycles_pages() {
        let view = demo_leader();
        let mut ui = open_ui();
        assert_eq!(ui.tab(), Tab::MyFarm);
        ui.tick_input(&key(KeyCode::Tab), 0.016, S, &view);
        assert_eq!(ui.tab(), Tab::AllFarms);
        ui.tick_input(&key(KeyCode::Tab), 0.016, S, &view);
        assert_eq!(ui.tab(), Tab::Invites);
        ui.tick_input(&key(KeyCode::Tab), 0.016, S, &view);
        assert_eq!(ui.tab(), Tab::MyFarm);
    }

    #[test]
    fn rename_flow_validates_and_sends() {
        let view = demo_leader();
        let mut ui = open_ui();
        click_item(&mut ui, &view, Hit::RenameStart);
        assert!(ui.renaming());
        // Unchanged or taken names can't be saved.
        assert!(!find(&ui, &view, Hit::RenameSave).unwrap().enabled);
        ui.rename.set_text("Sunny Acres");
        assert!(!find(&ui, &view, Hit::RenameSave).unwrap().enabled);
        ui.rename.set_text("Hollowbrook Farms");
        assert_eq!(
            click_item(&mut ui, &view, Hit::RenameSave),
            FarmsOutcome::Command(Command::RenameFarm {
                name: "Hollowbrook Farms".into()
            })
        );
        assert!(!ui.renaming());
        // Esc cancels the rename before it closes the panel.
        click_item(&mut ui, &view, Hit::RenameStart);
        assert_eq!(
            ui.tick_input(&key(KeyCode::Escape), 0.016, S, &view),
            FarmsOutcome::None
        );
        assert!(!ui.renaming());
    }

    #[test]
    fn open_join_toggle_flips_the_flag() {
        let view = demo_leader();
        let mut ui = open_ui();
        assert_eq!(
            click_item(&mut ui, &view, Hit::ToggleOpen),
            FarmsOutcome::Command(Command::SetOpenJoin(true))
        );
    }

    #[test]
    fn invite_and_cancel_commands() {
        let view = demo_leader();
        let mut ui = open_ui();
        ui.scroll = 0.0;
        // Scroll far enough that the invite rows are inside the clip area.
        ui.scroll = ui.build(&view, S).content_h;
        let g = geo(S);
        ui.scroll = (ui.build(&view, S).content_h - g.content.3).max(0.0);
        assert_eq!(
            click_item(&mut ui, &view, Hit::InvitePlayer("Fenna".into())),
            FarmsOutcome::Command(Command::Invite {
                player: "Fenna".into()
            })
        );
        assert_eq!(
            click_item(&mut ui, &view, Hit::CancelInvite("Wanderer".into())),
            FarmsOutcome::Command(Command::CancelInvite {
                player: "Wanderer".into()
            })
        );
    }

    #[test]
    fn content_scrolls_and_clamps() {
        let view = demo_leader();
        let mut ui = open_ui();
        let g = geo((1280, 720));
        let h = ui.build(&view, (1280, 720)).content_h;
        assert!(h > g.content.3, "the leader page needs scrolling at 720p");
        let mut c = InputCollector::default();
        c.scroll(0.0, -50.0);
        ui.tick_input(&c.take_tick(), 0.016, (1280, 720), &view);
        assert!(ui.scroll > 0.0);
        assert!(ui.scroll <= (h - g.content.3) + 0.01);
    }

    #[test]
    fn closing_state_ignores_input_and_sync_drops_stale_modals() {
        let mut ui = FarmsUi::new();
        assert_eq!(
            ui.tick_input(&key(KeyCode::Escape), 0.016, S, &demo_leader()),
            FarmsOutcome::None
        );
        ui.open();
        ui.ask_for_shot(ConfirmKind::Kick("Dag".into()));
        let mut view = demo_leader();
        if let Some(f) = &mut view.my_farm {
            f.members.retain(|m| m.name != "Dag");
        }
        ui.tick_input(&InputState::default(), 0.016, S, &view);
        assert!(!ui.confirm_open(), "kicked player vanished: modal dropped");
    }

    #[test]
    fn invite_tab_shows_a_count_badge_cmd() {
        let ui = open_ui();
        let frame = ui.build(&demo_visitor(), S);
        assert!(
            frame
                .fixed
                .iter()
                .any(|c| matches!(c, Cmd::Badge { n: 2, .. }))
        );
        let frame = ui.build(&demo_leader(), S);
        assert!(!frame.fixed.iter().any(|c| matches!(c, Cmd::Badge { .. })));
    }

    #[test]
    fn layout_fits_small_windows() {
        for s in [(1280, 720), (800, 600), (1920, 1080)] {
            let g = geo(s);
            assert!(g.panel.0 >= 0.0 && g.panel.0 + g.panel.2 <= s.0 as f32);
            assert!(g.panel.1 >= 0.0 && g.panel.1 + g.panel.3 <= s.1 as f32);
            assert!(g.content.3 > 80.0, "content area at {s:?}");
        }
    }
}
