//! Multiplayer menus: the Host / Join choice, the Host box (New Game /
//! Continue / Load Save) and the Join panel (invite code or server IP +
//! port, name, recent servers).

use std::net::{Ipv4Addr, SocketAddrV4};

use voxel_engine::input::{InputState, KeyCode, MouseButton};

use crate::text_field::{
    FieldEvent, TextField, filter_digits, filter_invite, filter_ip, filter_name,
};
use crate::theme::{self, Icon, Rect, State, Tone};
use crate::ui_draw::UiDraw;

pub const DEFAULT_PORT: u16 = 43933;
const HEADER_H: f32 = 64.0;

// ---------------------------------------------------------------------
// Card menus (Host / Join choice and the Host box)
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardId {
    HostGame,
    JoinGame,
    NewGame,
    Continue,
    LoadSave,
}

#[derive(Debug, Clone)]
pub struct Card {
    pub id: CardId,
    pub title: &'static str,
    pub sub: String,
    pub icon: Icon,
    pub tone: theme::Color,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardOutcome {
    None,
    Pick(CardId),
    Back,
}

#[derive(Debug, Clone)]
pub struct CardMenu {
    pub title: &'static str,
    pub icon: Icon,
    pub cards: Vec<Card>,
    /// `cards.len()` selects the Back button.
    pub selected: usize,
    hover: Option<usize>,
    pressed: bool,
}

struct CardLayout {
    k: f32,
    panel: Rect,
    cards: Vec<Rect>,
    back: Rect,
}

impl CardMenu {
    /// "Host a game" / "Join a game".
    pub fn choice() -> Self {
        Self {
            title: "Multiplayer",
            icon: Icon::People,
            cards: vec![
                Card {
                    id: CardId::HostGame,
                    title: "Host a game",
                    sub: "Play your world and invite friends to join".into(),
                    icon: Icon::Home,
                    tone: theme::GOOD,
                    enabled: true,
                },
                Card {
                    id: CardId::JoinGame,
                    title: "Join a game",
                    sub: "Use an invite code or a server address".into(),
                    icon: Icon::People,
                    tone: theme::INFO,
                    enabled: true,
                },
            ],
            selected: 0,
            hover: None,
            pressed: false,
        }
    }

    /// "Start a New Game" / "Continue" / "Load Save".
    pub fn host(has_saves: bool, continue_hint: &str, world_count: usize) -> Self {
        let mut menu = Self {
            title: "Host a game",
            icon: Icon::Home,
            cards: vec![
                Card {
                    id: CardId::NewGame,
                    title: "Start a New Game",
                    sub: "Pick a farmer and grow a brand new world".into(),
                    icon: Icon::Plus,
                    tone: theme::GOLD,
                    enabled: true,
                },
                Card {
                    id: CardId::Continue,
                    title: "Continue",
                    sub: String::new(),
                    icon: Icon::Play,
                    tone: theme::GOOD,
                    enabled: false,
                },
                Card {
                    id: CardId::LoadSave,
                    title: "Load Save",
                    sub: String::new(),
                    icon: Icon::Disk,
                    tone: theme::INFO,
                    enabled: false,
                },
            ],
            selected: 0,
            hover: None,
            pressed: false,
        };
        menu.set_saves(has_saves, continue_hint, world_count);
        menu
    }

    /// Updates the save-dependent cards (disabled with zero saves).
    pub fn set_saves(&mut self, has_saves: bool, continue_hint: &str, world_count: usize) {
        for card in &mut self.cards {
            match card.id {
                CardId::Continue => {
                    card.enabled = has_saves;
                    card.sub = if has_saves {
                        continue_hint.to_owned()
                    } else {
                        "No saved worlds yet".into()
                    };
                }
                CardId::LoadSave => {
                    card.enabled = has_saves;
                    card.sub = match (has_saves, world_count) {
                        (false, _) => "No saved worlds yet".into(),
                        (true, 1) => "Choose from 1 saved world".into(),
                        (true, n) => format!("Choose from {n} saved worlds"),
                    };
                }
                _ => {}
            }
        }
        if self.selected < self.cards.len() && !self.cards[self.selected].enabled {
            self.selected = self.first_enabled();
        }
    }

    fn first_enabled(&self) -> usize {
        self.cards
            .iter()
            .position(|c| c.enabled)
            .unwrap_or(self.cards.len())
    }

    fn layout(&self, surface: (u32, u32)) -> CardLayout {
        let k = theme::menu_k(surface);
        let w = (580.0 * k).min(surface.0 as f32 - 24.0);
        let card_h = 92.0 * k;
        let gap = 12.0 * k;
        let n = self.cards.len() as f32;
        let h = HEADER_H * k + 20.0 * k + n * (card_h + gap) + 46.0 * k + 40.0 * k;
        let x = (surface.0 as f32 - w) * 0.5;
        let y = (surface.1 as f32 - h) * 0.5;
        let cards = (0..self.cards.len())
            .map(|i| {
                (
                    x + 24.0 * k,
                    y + HEADER_H * k + 20.0 * k + i as f32 * (card_h + gap),
                    w - 48.0 * k,
                    card_h,
                )
            })
            .collect();
        CardLayout {
            k,
            panel: (x, y, w, h),
            cards,
            back: (
                x + 24.0 * k,
                y + h - 46.0 * k - 22.0 * k,
                w - 48.0 * k,
                46.0 * k,
            ),
        }
    }

    fn step(&mut self, dir: isize) {
        let n = self.cards.len() + 1;
        let mut i = self.selected;
        for _ in 0..n {
            i = (i as isize + dir).rem_euclid(n as isize) as usize;
            if i == self.cards.len() || self.cards[i].enabled {
                self.selected = i;
                return;
            }
        }
    }

    pub fn tick(&mut self, input: &InputState, surface: (u32, u32)) -> CardOutcome {
        self.pressed = input.mouse_button_down(MouseButton::Left);
        let l = self.layout(surface);
        self.hover = None;
        if let Some((x, y)) = input.cursor_position() {
            for (i, r) in l.cards.iter().enumerate() {
                if theme::in_rect(*r, x, y) && self.cards[i].enabled {
                    self.hover = Some(i);
                }
            }
            if theme::in_rect(l.back, x, y) {
                self.hover = Some(self.cards.len());
            }
        }
        if let Some(h) = self.hover {
            self.selected = h;
        }
        if input.key_pressed(KeyCode::Escape) {
            return CardOutcome::Back;
        }
        if input.key_pressed(KeyCode::ArrowUp) {
            self.step(-1);
        }
        if input.key_pressed(KeyCode::ArrowDown) || input.key_pressed(KeyCode::Tab) {
            self.step(1);
        }
        let enter = input.key_pressed(KeyCode::Enter) || input.key_pressed(KeyCode::NumpadEnter);
        if enter || (self.hover.is_some() && input.mouse_button_pressed(MouseButton::Left)) {
            if self.selected == self.cards.len() {
                return CardOutcome::Back;
            }
            let card = &self.cards[self.selected];
            if card.enabled {
                return CardOutcome::Pick(card.id);
            }
        }
        CardOutcome::None
    }

    pub fn draw(&self, ui: &mut UiDraw, width: u32, height: u32, time: f32) {
        let l = self.layout((width, height));
        let k = l.k;
        theme::glass(ui, l.panel, k);
        theme::header(ui, l.panel, k, HEADER_H * k, self.icon, self.title);
        for (i, card) in self.cards.iter().enumerate() {
            let state = State {
                selected: self.selected == i,
                hover: self.hover == Some(i),
                pressed: self.pressed,
            };
            draw_card(ui, l.cards[i], k, card, state, time);
        }
        let state = State {
            selected: self.selected == self.cards.len(),
            hover: self.hover == Some(self.cards.len()),
            pressed: self.pressed,
        };
        theme::button_tone(
            ui,
            l.back,
            k,
            Some(Icon::Home),
            "Go Back",
            20.0 * k,
            state,
            true,
            Tone::Neutral,
        );
    }
}

fn draw_card(ui: &mut UiDraw, r: Rect, k: f32, card: &Card, state: State, time: f32) {
    let (x, y, w, h) = r;
    let was = ui.opacity();
    if !card.enabled {
        ui.set_opacity(was * 0.4);
    }
    let state = if card.enabled {
        state
    } else {
        State::default()
    };
    let radius = 12.0 * k;
    let lift = if state.active() { -2.0 * k } else { 0.0 };
    let y = y + lift;
    ui.rounded_rect(x, y + 4.0, w, h, radius, [0.0, 0.0, 0.0, 0.32]);
    let border = if state.selected {
        theme::GOLD
    } else if state.hover {
        theme::rgb(150, 190, 180, 0.9)
    } else {
        theme::rgb(120, 140, 140, 0.4)
    };
    ui.rounded_rect(x, y, w, h, radius, border);
    let (top, bottom) = if state.down() {
        (theme::rgb(84, 74, 40, 0.98), theme::rgb(52, 44, 24, 0.98))
    } else if state.active() {
        (theme::rgb(58, 78, 76, 0.98), theme::rgb(30, 42, 46, 0.98))
    } else {
        (theme::rgb(36, 48, 52, 0.96), theme::rgb(20, 28, 32, 0.96))
    };
    ui.rounded_gradient(
        (x + 1.5, y + 1.5, w - 3.0, h - 3.0),
        radius - 1.5,
        top,
        bottom,
    );
    // Icon chip.
    let chip = [x + 16.0 * k + 30.0 * k, y + h * 0.5];
    let pulse = if state.active() {
        1.0 + 0.05 * (time * 5.0).sin()
    } else {
        1.0
    };
    let tau = std::f32::consts::TAU;
    ui.arc(
        chip,
        0.0,
        33.0 * k * pulse,
        0.0,
        tau,
        28,
        theme::fade(card.tone, 0.28),
    );
    ui.arc(
        chip,
        0.0,
        29.0 * k,
        0.0,
        tau,
        28,
        theme::rgb(12, 18, 20, 0.92),
    );
    ui.arc(
        chip,
        27.0 * k,
        29.0 * k,
        0.0,
        tau,
        28,
        theme::fade(card.tone, 0.85),
    );
    theme::icon(ui, card.icon, chip, 34.0 * k);
    let tx = x + 16.0 * k + 60.0 * k + 20.0 * k;
    theme::text_left(
        ui,
        true,
        23.0 * k,
        tx,
        y + h * 0.5 - 13.0 * k,
        card.title,
        if state.active() {
            theme::GOLD
        } else {
            theme::INK
        },
    );
    let sub = theme::fit(ui, false, 15.0 * k, &card.sub, w - (tx - x) - 44.0 * k);
    theme::text_left(
        ui,
        false,
        15.0 * k,
        tx,
        y + h * 0.5 + 15.0 * k,
        &sub,
        theme::MUTED,
    );
    // Chevron.
    let c = [
        x + w - 26.0 * k + if state.active() { 3.0 * k } else { 0.0 },
        y + h * 0.5,
    ];
    let col = if state.active() {
        theme::GOLD
    } else {
        theme::MUTED
    };
    ui.line(
        [c[0] - 5.0 * k, c[1] - 9.0 * k],
        [c[0] + 3.0 * k, c[1]],
        3.0 * k,
        col,
    );
    ui.line(
        [c[0] + 3.0 * k, c[1]],
        [c[0] - 5.0 * k, c[1] + 9.0 * k],
        3.0 * k,
        col,
    );
    ui.set_opacity(was);
}

// ---------------------------------------------------------------------
// Join panel
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinTab {
    Invite,
    Ip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Invite,
    Ip,
    Port,
    Name,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JoinHit {
    None,
    Tab(JoinTab),
    Field(Focus),
    Recent(usize),
    Connect,
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinOutcome {
    None,
    Back,
    Join { addr: SocketAddrV4, invite: bool },
}

#[derive(Debug, Clone)]
pub struct JoinUi {
    pub tab: JoinTab,
    pub invite: TextField,
    pub ip: TextField,
    pub port: TextField,
    pub name: TextField,
    pub error: Option<String>,
    recent: Vec<crate::profile::RecentServer>,
    hover: JoinHit,
    pressed: bool,
    clock: f32,
}

struct JoinLayout {
    k: f32,
    panel: Rect,
    tab_invite: Rect,
    tab_ip: Rect,
    invite: Rect,
    ip: Rect,
    port: Rect,
    name: Rect,
    note_y: f32,
    recent_label_y: f32,
    recent: Vec<Rect>,
    error_y: f32,
    connect: Rect,
    back: Rect,
}

const MAX_RECENT_SHOWN: usize = 3;

impl JoinUi {
    pub fn new(name: &str, recent: Vec<crate::profile::RecentServer>) -> Self {
        let mut port = TextField::new(5, filter_digits);
        port.set_text(&DEFAULT_PORT.to_string());
        let mut name_field = TextField::new(16, filter_name);
        name_field.set_text(name);
        let mut invite = TextField::new(24, filter_invite);
        invite.focused = true;
        Self {
            tab: JoinTab::Invite,
            invite,
            ip: TextField::new(21, filter_ip),
            port,
            name: name_field,
            error: None,
            recent,
            hover: JoinHit::None,
            pressed: false,
            clock: 0.0,
        }
    }

    /// Fills the fields with fake data (screenshots).
    pub fn demo(&mut self, code: &str, error: Option<&str>) {
        self.invite.set_text(&format_invite(code));
        self.invite.focused = true;
        self.error = error.map(str::to_owned);
    }

    fn layout(&self, surface: (u32, u32)) -> JoinLayout {
        let k = theme::menu_k(surface);
        let w = (640.0 * k).min(surface.0 as f32 - 24.0);
        let shown = self.recent.len().min(MAX_RECENT_SHOWN);
        let recent_h = if shown == 0 {
            0.0
        } else {
            26.0 * k + shown as f32 * 40.0 * k
        };
        let h = (HEADER_H + 82.0 + 112.0 + 86.0) * k + recent_h + 28.0 * k + 70.0 * k;
        let x = (surface.0 as f32 - w) * 0.5;
        let y = ((surface.1 as f32 - h) * 0.5).max(8.0);
        let px = x + 28.0 * k;
        let pw = w - 56.0 * k;
        let ty = y + (HEADER_H + 14.0) * k;
        let tab_w = (pw - 10.0 * k) * 0.5;
        let fy = ty + 40.0 * k + 36.0 * k;
        let gap = 14.0 * k;
        let port_w = 130.0 * k;
        let ny = fy + 54.0 * k + 44.0 * k + 24.0 * k;
        let ry = ny + 46.0 * k + 20.0 * k;
        let recent = (0..shown)
            .map(|i| (px, ry + 26.0 * k + i as f32 * 40.0 * k, pw, 34.0 * k))
            .collect();
        JoinLayout {
            k,
            panel: (x, y, w, h),
            tab_invite: (px, ty, tab_w, 38.0 * k),
            tab_ip: (px + tab_w + 10.0 * k, ty, tab_w, 38.0 * k),
            invite: (px, fy, pw, 54.0 * k),
            ip: (px, fy, pw - port_w - gap, 54.0 * k),
            port: (px + pw - port_w, fy, port_w, 54.0 * k),
            name: (px, ny, pw, 46.0 * k),
            note_y: fy + 54.0 * k + 22.0 * k,
            recent_label_y: ry + 8.0 * k,
            recent,
            error_y: y + h - 70.0 * k - 12.0 * k,
            connect: (
                px,
                y + h - 56.0 * k - 12.0 * k,
                pw * 0.62 - 7.0 * k,
                50.0 * k,
            ),
            back: (
                px + pw * 0.62 + 7.0 * k,
                y + h - 56.0 * k - 12.0 * k,
                pw * 0.38 - 7.0 * k,
                50.0 * k,
            ),
        }
    }

    fn visible_fields(&self) -> Vec<Focus> {
        match self.tab {
            JoinTab::Invite => vec![Focus::Invite, Focus::Name],
            JoinTab::Ip => vec![Focus::Ip, Focus::Port, Focus::Name],
        }
    }

    fn field_mut(&mut self, f: Focus) -> &mut TextField {
        match f {
            Focus::Invite => &mut self.invite,
            Focus::Ip => &mut self.ip,
            Focus::Port => &mut self.port,
            Focus::Name => &mut self.name,
        }
    }

    pub fn focus(&self) -> Option<Focus> {
        [Focus::Invite, Focus::Ip, Focus::Port, Focus::Name]
            .into_iter()
            .find(|f| match f {
                Focus::Invite => self.invite.focused,
                Focus::Ip => self.ip.focused,
                Focus::Port => self.port.focused,
                Focus::Name => self.name.focused,
            })
    }

    pub fn set_focus(&mut self, to: Focus) {
        for f in [Focus::Invite, Focus::Ip, Focus::Port, Focus::Name] {
            self.field_mut(f).focused = f == to;
        }
    }

    pub fn set_tab(&mut self, tab: JoinTab) {
        if self.tab != tab {
            self.tab = tab;
            self.error = None;
            self.set_focus(match tab {
                JoinTab::Invite => Focus::Invite,
                JoinTab::Ip => Focus::Ip,
            });
        }
    }

    /// Invite progress for the live hint: `Ok(true)` valid, `Ok(false)`
    /// incomplete, `Err` malformed.
    pub fn invite_state(&self) -> Result<bool, ()> {
        let raw = strip_invite(self.invite.text());
        if raw.is_empty() {
            return Ok(false);
        }
        if raw.chars().count() < 10 {
            return Ok(false);
        }
        voxel_net::decode_invite(&raw).map(|_| true).map_err(|_| ())
    }

    /// Validates the visible form. `Ok((addr, name))` when connectable.
    pub fn validate(&self) -> Result<(SocketAddrV4, String), (Focus, String)> {
        let name = self.name.text().to_owned();
        if !voxel_net::is_valid_username(&name) {
            return Err((
                Focus::Name,
                "Your name must be 4 to 16 letters or digits.".into(),
            ));
        }
        let addr = match self.tab {
            JoinTab::Invite => {
                let raw = strip_invite(self.invite.text());
                match voxel_net::decode_invite(&raw) {
                    Ok(addr) => addr,
                    Err(_) => {
                        return Err((
                            Focus::Invite,
                            "That invite code is not valid. Check it and try again.".into(),
                        ));
                    }
                }
            }
            JoinTab::Ip => {
                let ip: Ipv4Addr = self.ip.text().parse().map_err(|_| {
                    (
                        Focus::Ip,
                        "Enter a valid server IP address, like 203.0.113.5.".to_owned(),
                    )
                })?;
                let port: u16 = self.port.text().parse().ok().filter(|p| *p != 0).ok_or((
                    Focus::Port,
                    "The port must be between 1 and 65535.".to_owned(),
                ))?;
                SocketAddrV4::new(ip, port)
            }
        };
        Ok((addr, name))
    }

    fn hit(&self, surface: (u32, u32), x: f32, y: f32) -> JoinHit {
        let l = self.layout(surface);
        if theme::in_rect(l.connect, x, y) {
            return JoinHit::Connect;
        }
        if theme::in_rect(l.back, x, y) {
            return JoinHit::Back;
        }
        if theme::in_rect(l.tab_invite, x, y) {
            return JoinHit::Tab(JoinTab::Invite);
        }
        if theme::in_rect(l.tab_ip, x, y) {
            return JoinHit::Tab(JoinTab::Ip);
        }
        match self.tab {
            JoinTab::Invite if theme::in_rect(l.invite, x, y) => {
                return JoinHit::Field(Focus::Invite);
            }
            JoinTab::Ip if theme::in_rect(l.ip, x, y) => return JoinHit::Field(Focus::Ip),
            JoinTab::Ip if theme::in_rect(l.port, x, y) => return JoinHit::Field(Focus::Port),
            _ => {}
        }
        if theme::in_rect(l.name, x, y) {
            return JoinHit::Field(Focus::Name);
        }
        for (i, r) in l.recent.iter().enumerate() {
            if theme::in_rect(*r, x, y) {
                return JoinHit::Recent(i);
            }
        }
        JoinHit::None
    }

    fn field_rect(&self, l: &JoinLayout, f: Focus) -> (Rect, f32) {
        match f {
            Focus::Invite => (l.invite, 26.0),
            Focus::Ip => (l.ip, 22.0),
            Focus::Port => (l.port, 22.0),
            Focus::Name => (l.name, 20.0),
        }
    }

    /// Persists the name and the server, returning the join request.
    fn commit(&self, addr: SocketAddrV4, invite: bool, name: &str) -> JoinOutcome {
        crate::profile::save_username(name);
        crate::profile::remember_server(addr, invite);
        JoinOutcome::Join { addr, invite }
    }

    pub fn tick(&mut self, input: &InputState, dt: f32, surface: (u32, u32)) -> JoinOutcome {
        self.clock += dt;
        self.pressed = input.mouse_button_down(MouseButton::Left);
        let l = self.layout(surface);
        self.hover = input
            .cursor_position()
            .map_or(JoinHit::None, |(x, y)| self.hit(surface, x, y));
        if input.key_pressed(KeyCode::Escape) {
            return JoinOutcome::Back;
        }

        // Typing into the focused field.
        let mut submit = false;
        if let Some(f) = self.focus() {
            let event = self.field_mut(f).tick(input, dt);
            match event {
                FieldEvent::Changed => {
                    self.error = None;
                    self.after_edit(f);
                }
                FieldEvent::TabNext => {
                    let order = self.visible_fields();
                    let at = order.iter().position(|x| *x == f).unwrap_or(0);
                    self.set_focus(order[(at + 1) % order.len()]);
                }
                FieldEvent::Submit => submit = true,
                _ => {}
            }
        }

        if input.mouse_button_pressed(MouseButton::Left) {
            match self.hover {
                JoinHit::Tab(t) => self.set_tab(t),
                JoinHit::Field(f) => {
                    self.set_focus(f);
                    let (r, size) = self.field_rect(&l, f);
                    let (cx, _) = input.cursor_position().unwrap_or((0.0, 0.0));
                    let shift =
                        input.key_down(KeyCode::ShiftLeft) || input.key_down(KeyCode::ShiftRight);
                    let k = l.k;
                    self.field_mut(f)
                        .click(cx - r.0 - 12.0 * k, size * k, r.2 - 24.0 * k, shift);
                }
                JoinHit::Recent(i) => {
                    if let Some(server) = self.recent.get(i).copied() {
                        let name = self.name.text().to_owned();
                        if voxel_net::is_valid_username(&name) {
                            return self.commit(server.addr, server.invite, &name);
                        }
                        self.set_focus(Focus::Name);
                        self.error = Some("Your name must be 4 to 16 letters or digits.".into());
                    }
                }
                JoinHit::Connect => submit = true,
                JoinHit::Back => return JoinOutcome::Back,
                JoinHit::None => {}
            }
        }

        if submit {
            match self.validate() {
                Ok((addr, name)) => {
                    let invite = self.tab == JoinTab::Invite;
                    return self.commit(addr, invite, &name);
                }
                Err((focus, msg)) => {
                    self.set_focus(focus);
                    self.error = Some(msg);
                }
            }
        }
        JoinOutcome::None
    }

    /// Per-field normalisation after an edit.
    fn after_edit(&mut self, f: Focus) {
        match f {
            Focus::Invite => {
                let text = format_invite(self.invite.text());
                self.invite.set_text(&text);
            }
            Focus::Ip => {
                // A pasted "1.2.3.4:5678" fills the port too.
                if let Some((ip, port)) = self.ip.text().split_once(':') {
                    let (ip, port) = (ip.to_owned(), port.to_owned());
                    self.ip.set_text(&ip);
                    if !port.is_empty() {
                        self.port.set_text(&port);
                    }
                    self.set_focus(Focus::Port);
                }
            }
            _ => {}
        }
    }

    pub fn draw(&self, ui: &mut UiDraw, width: u32, height: u32, enabled: bool) {
        let l = self.layout((width, height));
        let k = l.k;
        let time = self.clock;
        theme::glass(ui, l.panel, k);
        theme::header(ui, l.panel, k, HEADER_H * k, Icon::People, "Join a game");
        let hover = |h: JoinHit| self.hover == h && enabled;
        theme::tab(
            ui,
            l.tab_invite,
            k,
            "Invite code",
            self.tab == JoinTab::Invite,
            hover(JoinHit::Tab(JoinTab::Invite)),
        );
        theme::tab(
            ui,
            l.tab_ip,
            k,
            "Server IP",
            self.tab == JoinTab::Ip,
            hover(JoinHit::Tab(JoinTab::Ip)),
        );
        let label_size = 14.0 * k;
        let px = l.invite.0;
        let ly = l.invite.1 - 14.0 * k;
        let (note, note_color): (String, theme::Color) = match self.tab {
            JoinTab::Invite => {
                theme::field_label(ui, px, ly, label_size, "Game invite code");
                let border = match self.invite_state() {
                    Err(()) => Some(theme::BAD),
                    Ok(true) => Some(theme::GOOD),
                    Ok(false) => None,
                };
                self.invite
                    .draw(ui, l.invite, k, 26.0 * k, "XXXXX-XXXXX", time, border);
                match self.invite_state() {
                    Ok(true) => ("Invite code looks good".into(), theme::GOOD),
                    Err(()) => ("This invite code is not valid".into(), theme::BAD),
                    Ok(false) => {
                        let n = strip_invite(self.invite.text()).chars().count();
                        if n == 0 {
                            (
                                "Ask your friend for the code from their pause menu".into(),
                                theme::MUTED,
                            )
                        } else {
                            (format!("{n} of 10 characters"), theme::MUTED)
                        }
                    }
                }
            }
            JoinTab::Ip => {
                theme::field_label(ui, px, ly, label_size, "Server IP");
                theme::field_label(ui, l.port.0, ly, label_size, "Port");
                self.ip
                    .draw(ui, l.ip, k, 22.0 * k, "203.0.113.5", time, None);
                self.port.draw(ui, l.port, k, 22.0 * k, "43933", time, None);
                (
                    format!("Default port is {DEFAULT_PORT}. Paste ip:port to fill both."),
                    theme::MUTED,
                )
            }
        };
        let mark = match note_color {
            c if c == theme::GOOD => Some(Icon::Check),
            c if c == theme::BAD => Some(Icon::Warning),
            _ => None,
        };
        let nx = if let Some(mark) = mark {
            theme::icon(ui, mark, [px + 8.0 * k, l.note_y], 16.0 * k);
            px + 24.0 * k
        } else {
            px
        };
        theme::text_left(ui, false, 14.0 * k, nx, l.note_y, &note, note_color);
        theme::field_label(ui, px, l.name.1 - 14.0 * k, label_size, "Your name");
        self.name
            .draw(ui, l.name, k, 20.0 * k, "Farmer name", time, None);

        if !l.recent.is_empty() {
            theme::field_label(ui, px, l.recent_label_y, label_size, "Recent servers");
            for (i, r) in l.recent.iter().enumerate() {
                let state = State {
                    selected: false,
                    hover: hover(JoinHit::Recent(i)),
                    pressed: self.pressed,
                };
                ui.rounded_rect(r.0, r.1, r.2, r.3, 8.0 * k, theme::rgb(10, 15, 18, 0.35));
                theme::row(ui, *r, k, state);
                theme::icon(ui, Icon::Map, [r.0 + 22.0 * k, r.1 + r.3 * 0.5], 22.0 * k);
                let text = self.recent[i].label();
                theme::text_left(
                    ui,
                    true,
                    17.0 * k,
                    r.0 + 44.0 * k,
                    r.1 + r.3 * 0.5,
                    &text,
                    state.ink(),
                );
                theme::text_right(
                    ui,
                    false,
                    14.0 * k,
                    r.0 + r.2 - 14.0 * k,
                    r.1 + r.3 * 0.5,
                    "Click to join",
                    theme::MUTED,
                );
            }
        }
        if let Some(err) = &self.error {
            let line = theme::fit(ui, true, 15.0 * k, err, l.panel.2 - 90.0 * k);
            theme::icon(ui, Icon::Warning, [px + 10.0 * k, l.error_y], 20.0 * k);
            theme::text_left(
                ui,
                true,
                15.0 * k,
                px + 28.0 * k,
                l.error_y,
                &line,
                theme::BAD,
            );
        }
        let st = |h: JoinHit| State {
            selected: false,
            hover: hover(h),
            pressed: self.pressed,
        };
        theme::button_tone(
            ui,
            l.connect,
            k,
            Some(Icon::Play),
            "Connect",
            21.0 * k,
            st(JoinHit::Connect),
            true,
            Tone::Success,
        );
        theme::button_tone(
            ui,
            l.back,
            k,
            Some(Icon::Home),
            "Go Back",
            20.0 * k,
            st(JoinHit::Back),
            true,
            Tone::Neutral,
        );
    }
}

/// `A-Z0-9` only, upper-cased, at most 10 chars.
pub fn strip_invite(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .take(10)
        .collect()
}

/// `XXXXX-XXXXX` while typing (the dash appears after the 5th char).
pub fn format_invite(text: &str) -> String {
    let raw = strip_invite(text);
    if raw.len() > 5 {
        format!("{}-{}", &raw[..5], &raw[5..])
    } else {
        raw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_engine::input::InputCollector;

    const SURFACE: (u32, u32) = (1600, 900);

    fn tick_keys(keys: &[KeyCode]) -> InputState {
        let mut c = InputCollector::default();
        for k in keys {
            c.key(*k, true);
        }
        c.take_tick()
    }

    #[test]
    fn invite_formatting() {
        assert_eq!(format_invite("ab cde-f1g2h3x"), "ABCDE-F1G2H");
        assert_eq!(format_invite("abcde"), "ABCDE");
        assert_eq!(format_invite("abcdef"), "ABCDE-F");
        assert_eq!(strip_invite("a-b c"), "ABC");
    }

    #[test]
    fn join_defaults_and_validation() {
        let mut j = JoinUi::new("Farmer", Vec::new());
        assert_eq!(j.port.text(), "43933");
        // Bad invite.
        j.invite.set_text("ABCDE");
        assert!(matches!(j.validate(), Err((Focus::Invite, _))));
        // Bad name wins first.
        j.name.set_text("ab");
        assert!(matches!(j.validate(), Err((Focus::Name, _))));
        // Server IP tab.
        j.name.set_text("Farmer");
        j.set_tab(JoinTab::Ip);
        j.ip.set_text("203.0.113.5");
        let (addr, name) = j.validate().expect("valid");
        assert_eq!(
            addr,
            SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 5), 43933)
        );
        assert_eq!(name, "Farmer");
        j.port.set_text("0");
        assert!(matches!(j.validate(), Err((Focus::Port, _))));
        j.port.set_text("70000");
        assert!(matches!(j.validate(), Err((Focus::Port, _))));
        j.port.set_text("43933");
        j.ip.set_text("999.1.1.1");
        assert!(matches!(j.validate(), Err((Focus::Ip, _))));
    }

    #[test]
    fn invite_round_trips_through_the_form() {
        let want = SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, 23), 43933);
        let code = voxel_net::encode_invite(want);
        let mut j = JoinUi::new("Farmer", Vec::new());
        j.invite.set_text(&format_invite(&code.to_lowercase()));
        assert_eq!(j.invite_state(), Ok(true));
        assert_eq!(j.validate().expect("valid").0, want);
    }

    #[test]
    fn tab_key_cycles_visible_fields() {
        let mut j = JoinUi::new("Farmer", Vec::new());
        assert_eq!(j.focus(), Some(Focus::Invite));
        j.tick(&tick_keys(&[KeyCode::Tab]), 0.016, SURFACE);
        assert_eq!(j.focus(), Some(Focus::Name));
        j.tick(&tick_keys(&[KeyCode::Tab]), 0.016, SURFACE);
        assert_eq!(j.focus(), Some(Focus::Invite));
        j.set_tab(JoinTab::Ip);
        assert_eq!(j.focus(), Some(Focus::Ip));
        j.tick(&tick_keys(&[KeyCode::Tab]), 0.016, SURFACE);
        assert_eq!(j.focus(), Some(Focus::Port));
    }

    #[test]
    fn pasted_ip_with_port_splits() {
        let mut j = JoinUi::new("Farmer", Vec::new());
        j.set_tab(JoinTab::Ip);
        j.ip.set_text("10.0.0.2:5000");
        j.after_edit(Focus::Ip);
        assert_eq!(j.ip.text(), "10.0.0.2");
        assert_eq!(j.port.text(), "5000");
        assert_eq!(j.focus(), Some(Focus::Port));
    }

    #[test]
    fn invalid_submit_shows_inline_error_and_escape_goes_back() {
        let mut j = JoinUi::new("Farmer", Vec::new());
        j.invite.set_text("ZZZZZ");
        assert_eq!(
            j.tick(&tick_keys(&[KeyCode::Enter]), 0.016, SURFACE),
            JoinOutcome::None
        );
        assert!(j.error.is_some());
        assert_eq!(
            j.tick(&tick_keys(&[KeyCode::Escape]), 0.016, SURFACE),
            JoinOutcome::Back
        );
    }

    #[test]
    fn card_menu_skips_disabled_cards() {
        let mut m = CardMenu::host(false, "", 0);
        assert!(!m.cards[1].enabled && !m.cards[2].enabled);
        assert_eq!(m.selected, 0);
        // Down goes to Back, never onto a disabled card.
        assert_eq!(
            m.tick(&tick_keys(&[KeyCode::ArrowDown]), SURFACE),
            CardOutcome::None
        );
        assert_eq!(m.selected, 3);
        assert_eq!(
            m.tick(&tick_keys(&[KeyCode::Enter]), SURFACE),
            CardOutcome::Back
        );
        m.set_saves(true, "Save slot 2 · 1 hour ago", 2);
        assert!(m.cards[1].enabled && m.cards[2].enabled);
        assert_eq!(m.cards[2].sub, "Choose from 2 saved worlds");
    }

    #[test]
    fn card_menu_enter_picks_and_escape_backs() {
        let mut m = CardMenu::choice();
        assert_eq!(
            m.tick(&tick_keys(&[KeyCode::Enter]), SURFACE),
            CardOutcome::Pick(CardId::HostGame)
        );
        assert_eq!(
            m.tick(&tick_keys(&[KeyCode::Escape]), SURFACE),
            CardOutcome::Back
        );
    }
}
