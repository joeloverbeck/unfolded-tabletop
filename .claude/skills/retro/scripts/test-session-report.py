"""Regression cases for the session report command, run by scripts/check."""

import json
import subprocess
import tempfile
import unittest
from pathlib import Path


def call(ident, name="Bash", at="2026-01-01T10:00:00.000Z", **given):
    block = {"type": "tool_use", "id": ident, "name": name, "input": given}
    return {"type": "assistant", "timestamp": at, "message": {"content": [block]}}


def result(ident, content, at="2026-01-01T10:00:01.000Z", error=False):
    block = {"type": "tool_result", "tool_use_id": ident, "content": content, "is_error": error}
    return {"type": "user", "timestamp": at, "message": {"content": [block]}}


def notice(task, ident, status, summary, operation="enqueue"):
    named = f"<tool-use-id>{ident}</tool-use-id>\n" if ident else ""
    content = (f"<task-notification>\n<task-id>{task}</task-id>\n{named}"
               f"<status>{status}</status>\n<summary>{summary}</summary>\n</task-notification>")
    return {"type": "queue-operation", "operation": operation, "content": content,
            "timestamp": "2026-01-01T10:05:00.000Z"}


class SessionReportTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.transcript = Path(work.name) / "session.jsonl"

    def report(self, *records, options=(), tail="", status=0):
        if records:
            self.transcript.write_text("".join(json.dumps(r) + "\n" for r in records) + tail)
        done = subprocess.run(
            [Path(__file__).with_name("session-report"), self.transcript, *options],
            capture_output=True, text=True,
        )
        self.assertNotIn("Traceback", done.stderr)
        self.assertEqual(done.returncode, status, done.stdout + done.stderr)
        return done.stdout + done.stderr

    def test_a_call_and_its_untimed_copies_count_once_with_the_time(self):
        timed = [call("a", description="Read it"), result("a", "x" * 40, error=True)]
        copies = [{**r, "type": "api-request-blob", "timestamp": None} for r in timed]
        for name, records in (("copy last", timed + copies), ("copy first", copies + timed)):
            with self.subTest(name):
                text = self.report(*records)
                self.assertIn("1 calls, 0 compactions, 40 characters of results", text)
                self.assertRegex(text, r"1\.0 +Bash +Read it")
                self.assertRegex(text, r"errors: 1, .*\n +10:00:00 +Bash +Read it")

    def test_compactions_are_counted(self):
        boundary = {"type": "system", "subtype": "compact_boundary"}
        self.assertIn("0 calls, 2 compactions", self.report(boundary, boundary))

    def test_results_are_ranked_by_size_and_by_time(self):
        text = self.report(
            call("small", description="Slow and small"),
            result("small", "x", at="2026-01-01T10:01:30.000Z"),
            call("large", description="Fast and large"),
            result("large", [{"type": "text", "text": "y" * 500}]),
            options=["--top", "1"],
        )
        largest, slowest = text.split("largest results")[1].split("slowest calls")
        self.assertRegex(largest, r"500 +Bash +Fast and large")
        self.assertNotIn("Slow and small", largest)
        self.assertRegex(slowest, r"90\.0 +Bash +Slow and small")
        self.assertNotIn("Fast and large", slowest)

    def test_a_slow_call_shows_its_time_after_the_earlier_call_that_ended_last(self):
        text = self.report(
            call("probe", description="Slow probe"),
            call("rules", description="Read rules", at="2026-01-01T10:00:02.000Z"),
            call("more", description="Read more", at="2026-01-01T10:00:03.000Z"),
            result("probe", "x", at="2026-01-01T10:01:00.000Z"),
            result("rules", "x", at="2026-01-01T10:01:00.200Z"),
            result("more", "x", at="2026-01-01T10:01:00.500Z"),
            call("long", description="Long build", at="2026-01-01T10:02:00.000Z"),
            call("short", description="Short read", at="2026-01-01T10:02:01.000Z"),
            call("other", description="Other read", at="2026-01-01T10:02:02.000Z"),
            result("short", "x", at="2026-01-01T10:02:05.000Z"),
            result("other", "x", at="2026-01-01T10:02:08.000Z"),
            result("long", "x", at="2026-01-01T10:02:40.000Z"),
        )
        slowest = text.split("slowest calls")[1]
        self.assertRegex(slowest, r"60\.0 +Bash +Slow probe\n")
        self.assertRegex(slowest, r"58\.2 +Bash +Read rules \| 0\.2 after the end of: Slow probe\n")
        self.assertRegex(slowest, r"57\.5 +Bash +Read more \| 0\.3 after the end of: Read rules\n")
        self.assertRegex(slowest, r"40\.0 +Bash +Long build\n")
        self.assertRegex(slowest, r"4\.0 +Bash +Short read\n")
        self.assertRegex(slowest, r"6\.0 +Bash +Other read \| 3\.0 after the end of: Short read\n")

    def test_an_error_shows_one_short_line(self):
        text = self.report(
            call("a", name="Read", file_path="/some/file"),
            result("a", "first line\nsecond line " + "z" * 900, error=True),
        )
        line = next(l for l in text.splitlines() if "first line" in l)
        self.assertIn("/some/file", line)
        self.assertIn("second line", line)
        self.assertLess(len(line), 260)

    def test_what_the_report_leaves_out_is_named(self):
        text = self.report(
            call("a", command="sleep 9"),
            call("b", name="Read", file_path="/some/picture"),
            result("b", [{"type": "image"}]),
            tail='{"type": "assis',
        )
        self.assertIn("calls without a result: 1", text)
        self.assertIn("results with an image: 1", text)
        self.assertIn("unreadable lines: 1", text)

    def test_calls_that_a_hook_refused_are_counted_among_the_errors(self):
        text = self.report(
            call("a"), result("a", "PreToolUse:Bash hook error: Use another way.", error=True),
            call("b"), result("b", "Exit code 1", error=True),
        )
        self.assertIn("errors: 2, of which a hook refused 1", text)

    def test_a_call_that_failed_in_the_background_is_listed_once_among_the_errors(self):
        text = self.report(
            call("a", description="Run the full check"),
            result("a", "Command running in background with ID: one."),
            call("b", description="Watch the run", at="2026-01-01T10:00:02.000Z"),
            result("b", "Command running in background with ID: two."),
            call("c", description="Read a file", at="2026-01-01T10:00:03.000Z"),
            result("c", "Exit code 1", error=True),
            notice("one", "a", "failed", 'Background command "Run the full check" failed with exit code 101'),
            notice("one", "a", "failed", 'Background command "Run the full check" failed with exit code 101',
                   operation="remove"),
            notice("two", "b", "completed", 'Background command "Watch the run" completed (exit code 0)'),
        )
        self.assertIn("errors: 2, of which a hook refused 0 and 1 failed in the background\n", text)
        errors = text.split("errors: ")[1]
        self.assertRegex(errors, r"\n +10:00:00 +Bash +Run the full check \| .*exit code 101\n"
                                 r" +10:00:03 +Bash +Read a file \| Exit code 1\n$")
        self.assertNotIn("Watch the run", errors)

    def test_a_background_failure_of_a_call_outside_the_transcript_is_listed(self):
        for name, ident in (("unknown call", "gone"), ("no call named", None)):
            with self.subTest(name):
                text = self.report(notice("one", ident, "failed", "Something failed"))
                self.assertRegex(text, r"errors: 1, .*\n +10:05:00 +\? +\| Something failed\n")

    def test_a_notice_quoted_in_a_message_or_a_result_is_no_failure(self):
        quoted = notice("one", "a", "failed", "Something failed")["content"]
        text = self.report(
            call("a"), result("a", quoted),
            {"type": "queue-operation", "operation": "enqueue", "content": "Look at this: " + quoted},
        )
        self.assertIn("errors: 0,", text)

    def test_a_missing_transcript_is_an_error(self):
        self.assertIn("session.jsonl", self.report(status=2))


if __name__ == "__main__":
    unittest.main()
