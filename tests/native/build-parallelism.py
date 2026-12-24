"""Conservative CI native job selection; thresholds are policy, not measured peaks."""
import sys
import unittest

def select(mode, cpu, free_mib):
    if mode in ("1", "2", "4"):
        return int(mode)
    if mode != "auto" or cpu < 1 or free_mib < 0:
        raise ValueError("Invalid resource inputs")
    # Reserve 4 GiB for OS/GUI; budget 4 GiB per native job.
    for jobs in (4, 2):
        if cpu >= jobs and free_mib >= 4096 * (jobs + 1):
            return jobs
    return 1

class PolicyTests(unittest.TestCase):
    def test_auto(self):
        for cpu, mem, expected in [(8, 20480, 4), (8, 20479, 2), (4, 12288, 2), (4, 12287, 1), (1, 65536, 1), (2, 65536, 2)]:
            self.assertEqual(select("auto", cpu, mem), expected)
    def test_manual(self):
        for jobs in (1, 2, 4):
            self.assertEqual(select(str(jobs), 8, 65536), jobs)
    def test_invalid(self):
        with self.assertRaises(ValueError):
            select("bad", 8, 65536)

if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        unittest.main(argv=[sys.argv[0]])
    else:
        print(select(sys.argv[1], int(sys.argv[2]), int(sys.argv[3])))
