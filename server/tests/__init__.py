import logging

# Rejections are expected in these tests; keep their log lines out of the output.
logging.getLogger("vxmp_server").addHandler(logging.NullHandler())
