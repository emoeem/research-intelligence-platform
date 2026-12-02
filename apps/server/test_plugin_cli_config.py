from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path


SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("rp_server_plugin_cli_test", SERVER_DIR / "rp_server.py")
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)


class PluginCliConfigurationTests(unittest.TestCase):
    def test_default_plugin_cli_uses_current_orchestrator_crate(self) -> None:
        if rp_server._raw_bin_args is not None:
            self.skipTest("RP_PLUGIN_BIN_ARGS explicitly overrides the repository default")
        self.assertEqual(
            rp_server.PLUGIN_BIN_ARGS,
            ["run", "--offline", "-q", "-p", "plugin-orchestrator", "--bin", "rp-plugin", "--"],
        )


if __name__ == "__main__":
    unittest.main()
