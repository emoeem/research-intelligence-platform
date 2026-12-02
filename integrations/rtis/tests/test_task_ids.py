import importlib.util
import os
import tempfile
import unittest
from pathlib import Path


RTIS_SCRIPT = Path(__file__).resolve().parents[1] / "rtis.py"


class TaskIdTests(unittest.TestCase):
    def test_generated_ids_are_unique_within_the_same_second(self):
        with tempfile.TemporaryDirectory() as root:
            previous_root = os.environ.get("RTIS_ROOT")
            os.environ["RTIS_ROOT"] = root
            try:
                spec = importlib.util.spec_from_file_location("rtis_task_id_test", RTIS_SCRIPT)
                self.assertIsNotNone(spec)
                self.assertIsNotNone(spec.loader)
                rtis = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(rtis)
            finally:
                if previous_root is None:
                    os.environ.pop("RTIS_ROOT", None)
                else:
                    os.environ["RTIS_ROOT"] = previous_root

            ids = {rtis.new_id() for _ in range(1000)}

        self.assertEqual(len(ids), 1000)


if __name__ == "__main__":
    unittest.main()
