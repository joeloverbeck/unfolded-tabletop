"""Regression cases for the architecture report command, run by scripts/check."""

import subprocess
import tempfile
import unittest
from pathlib import Path


class ReportTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.report = Path(work.name) / "report.html"

    def check(self, *args, status=0):
        result = subprocess.run(
            [Path(__file__).with_name("check-report"), self.report, *args],
            capture_output=True, text=True,
        )
        self.assertNotIn("Traceback", result.stderr)
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        return result.stdout + result.stderr

    def test_vocabulary_applies_to_decoded_prose(self):
        for text in ("component", "comp&#111;nent", "comp&#x6f;nent",
                     "comp<span>&#111;</span>nent", "comp<!--comment-->onent"):
            with self.subTest(text=text):
                self.report.write_text(f"<p>{text}</p>")
                self.assertIn("component", self.check(status=1))
        self.report.write_text("<p>comp</p><p>onent</p>")
        self.check()

    def test_only_probe_source_is_exempt(self):
        source = "<pre><code>TargetName::Component(&amp;name)</code></pre>"
        probe = f"<details><summary>Probe source</summary>{source}</details>"
        self.report.write_text("<style>.component {}</style>" + probe)
        self.check()
        self.report.write_text(f"<details><summary>Evidence</summary>{source}</details>")
        self.assertIn("Component", self.check(status=1))
        for prose in ("<code>API</code>", "<pre>API</pre>", "<p>API</p>"):
            self.report.write_text(probe.replace(source, source + prose))
            self.assertIn("API", self.check(status=1))

    def test_mermaid_still_requires_deterministic_ids(self):
        diagram = "<pre class='draw mermaid'>graph TD</pre>"
        self.report.write_text(diagram + "<p>deterministicIds: true</p>")
        self.assertIn("deterministicIds", self.check(status=1))
        self.report.write_text(diagram + "<script>mermaid.initialize({deterministicIds: true})</script>")
        self.check()

    def test_compare_every_source_for_the_named_card(self):
        first = self.report.with_name("first.rs")
        second = self.report.with_name("second.rs")
        first.write_text("a < b\n")
        second.write_text("B & C")
        sources = ("--probe", "seat", first, "--probe", "seat", second)
        self.report.write_text(
            "<article id='other'><details class='probe'><pre><code>else</code></pre></details></article>"
            "<article id='seat'><details class='probe'><summary>Probe source</summary>"
            "<pre><code>a &lt; b\n</code></pre><pre><code>B &amp; C</code></pre>"
            "</details></article>"
        )
        self.assertIn("3 embedded probes", self.check(*sources))
        second.write_text("B")
        self.assertIn("seat probe 2", self.check(*sources, status=1))
        self.check(*sources[:3], status=1)
        self.check("--probe", "missing", first, status=1)

    def test_invalid_second_probe(self):
        for bad in ("", "a <b>name</b>", "a <!-- lost -->", " "):
            with self.subTest(bad=bad):
                self.report.write_text(
                    "<details class='probe'><pre><code>good</code></pre>"
                    f"<pre><code>{bad}</code></pre></details>"
                )
                self.check(status=1)

    def test_probe_must_close_inside_its_disclosure(self):
        self.report.write_text(
            "<article id='seat'><details class='probe'><summary>Probe source</summary>"
            "<pre><code>x</code></details></pre></article>"
        )
        self.assertIn("</details>", self.check(status=1))

    def test_bad_probe_cannot_publish_a_replacement(self):
        card = self.report.with_name("card.html")
        out = self.report.with_name("out.html")
        self.report.write_text("<article id='seat'>old</article>")
        args = ("--replace-card", "seat", card, "--output", out)
        card.write_text("<article id='seat'><details class='probe'></details></article>")
        self.assertIn("no <pre><code>", self.check(*args, status=1))
        expected = self.report.with_name("expected.py")
        expected.write_text("original")
        card.write_text(
            "<article id='seat'><details class='probe'>"
            "<pre><code>changed</code></pre></details></article>"
        )
        self.assertIn("seat probe 1", self.check(*args, "--probe", "seat", expected, status=1))
        self.assertFalse(out.exists())

    def test_edit_by_id_preserves_every_other_byte(self):
        prefix = "<!-- <article id='seat'> -->\r\n<article id='other'>π</article>"
        old = '<article title="a > b" id="seat">old</article>'
        suffix = "<article id='end'>last</article>\r\n"
        original = (prefix + old + suffix).encode()
        self.report.write_bytes(original)
        card = self.report.with_name("card.html")
        # A file, since this would overflow a single Linux command-line argument.
        new = "<article id='seat'>" + "test " * 30000 + "</article>"
        card.write_text(new + "\n")
        out = self.report.with_name("out.html")
        args = ("--replace-card", "seat", card, "--output", out)
        self.check(*args)
        self.assertEqual(out.read_bytes(), (prefix + new + suffix).encode())
        self.assertEqual(self.report.read_bytes(), original)
        self.check(*args, status=1)

    def test_refuse_ambiguous_or_invalid_edits_before_writing(self):
        card = self.report.with_name("card.html")
        out = self.report.with_name("out.html")
        seat = "<article id='seat'>seat</article>"
        other = "<article id='other'>other</article>"
        for before, after in (
            (other, seat), (seat * 2, seat), (seat, other), (seat, seat + other),
            (seat, seat[:-10]), (seat, seat.replace(">seat", ">API")),
            (seat, "<article id='seat'>" + other + "</article>"),
        ):
            with self.subTest(before=before, after=after):
                self.report.write_text(before)
                card.write_text(after)
                self.check("--replace-card", "seat", card, "--output", out, status=1)
                self.assertFalse(out.exists())
                self.assertEqual(self.report.read_text(), before)


if __name__ == "__main__":
    unittest.main()
