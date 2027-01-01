import unittest

import check_ci_shards as ccs

REAL = ccs.WORKFLOW.read_text(encoding="utf-8")
LAST = """          - os: ubuntu-latest
            name: gpu lib tests (ubuntu, lavapipe, rest)
"""


class CheckShards(unittest.TestCase):
    def broken(self, old, new):
        self.assertIn(old, REAL)
        return ccs.check_text(REAL.replace(old, new, 1))

    def test_real_workflow_is_clean(self):
        self.assertEqual(ccs.check_text(REAL), [])

    def test_missing_part(self):
        # Đổi hệ điều hành của một dòng: Linux thiếu `rest`, Windows chạy nó hai lần.
        errors = self.broken(LAST, LAST.replace("ubuntu-latest", "windows-latest"))
        self.assertEqual(len(errors), 2)

    def test_part_without_a_job(self):
        errors = self.broken("for p in offscreen-1 offscreen-2 rest;", "for p in offscreen-1 offscreen-2 rest extra;")
        self.assertEqual(len(errors), 2)

    def test_missing_integration(self):
        errors = self.broken("integration: true", "integration: false")
        self.assertEqual(len(errors), 1)
        self.assertIn("tích hợp", errors[0])

    def test_missing_job(self):
        self.assertEqual(len(ccs.check_text("jobs:\n")), 1)


if __name__ == "__main__":
    unittest.main()
