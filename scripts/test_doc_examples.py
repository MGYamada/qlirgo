"""Check example selection, generated Markdown, and stale report bindings."""

import argparse
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

from verify_doc_examples import Example, examples_from, observe, verify
from verify_release import invoke
from verify_review_records import validate


ANNOTATION = '<!-- qlirgo-example {"id":"sample","edition":"2026","expect":"illustrative","files":["sample.qli"]} -->'
EXAMPLE = ANNOTATION + "\n\n```qli\nsupplied_operation(q)\n```\n"


class DocumentationExamples(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.document = self.root / "example.md"
        self.document.write_text(EXAMPLE, encoding="utf-8")

    def test_only_annotated_live_fences_are_selected(self):
        text = "\n".join(("~~~~md", EXAMPLE, "~~~~", EXAMPLE)).replace("\n", "\r\n")
        example, = examples_from("example.md", text.encode("utf-8"))
        self.assertEqual(example.files, (("sample.qli", b"supplied_operation(q)\r\n"),))

    def test_quoted_rejection_is_checked_alongside_an_unquoted_example(self):
        text = (
            '> <!-- qlirgo-example {"id":"quoted-reject","edition":"2026","expect":"reject",'
            '"files":["bad.qli"],"diagnostic":"unknown_name"} -->\n>\n> ```qli\n'
            '> pub unitary fn fine(q: Q<Bit>) -> Q<Bit> { q }\n> ```\n\n' + EXAMPLE
        )
        rejection, sample = examples_from("example.md", text.encode())
        self.assertEqual((rejection.id, rejection.expectation, rejection.diagnostic),
                         ("quoted-reject", "reject", "unknown_name"))
        self.assertEqual(rejection.files, (("bad.qli", b"pub unitary fn fine(q: Q<Bit>) -> Q<Bit> { q }\n"),))
        self.assertEqual(sample.id, "sample")

    def test_quoted_fences_respect_nesting_and_preserve_source_whitespace(self):
        for expectation in ("check", "syntax"):
            with self.subTest(expectation=expectation):
                text = EXAMPLE.replace("illustrative", expectation).replace("supplied", "  supplied")
                nested = "".join("  > > " + line for line in text.splitlines(keepends=True))
                source = "> ~~~~md\n" + nested + "> ~~~~\n\n" + nested + "> ~~~~\n\n" + EXAMPLE
                selected, sample = examples_from("example.md", source.replace("\n", "\r\n").encode())
                self.assertEqual(selected.expectation, expectation)
                self.assertEqual(selected.files, (("sample.qli", b"  supplied_operation(q)\r\n"),))
                self.assertEqual(sample.expectation, "illustrative")
        with self.assertRaisesRegex(RuntimeError, "leaves its block quote"):
            list(examples_from("example.md", ("> " + EXAMPLE).encode()))

    def test_list_annotations_are_live_and_container_fences_stop_on_exit(self):
        bogus = '<!-- qlirgo-example {"id":"listed-bogus","expect":"bogus"} -->'
        for marker in ("- ", "+ ", "* ", "12. ", "2) "):
            with self.subTest(marker=marker):
                pad = " " * len(marker)
                source = marker + EXAMPLE.replace("\n", "\n" + pad).rstrip() + "\n"
                nested = "".join("> " + line for line in source.splitlines(keepends=True))
                for text in (source, nested):
                    item, = examples_from("list.md", text.encode())
                    self.assertEqual(item.files, (("sample.qli", b"supplied_operation(q)\n"),))
                for text in (source + "\n" + marker + bogus,
                             marker + "item\n" + pad + "```text\n" + pad + "unclosed\n\n" + bogus):
                    with self.assertRaisesRegex(RuntimeError, "Unsupported expectation"):
                        list(examples_from("list.md", text.encode()))

    def test_list_tabs_html_fences_and_indented_annotations(self):
        bogus = '<!-- qlirgo-example {"id":"listed-bogus","expect":"bogus"} -->'
        for before in ["-\t", "1.\t", "<!--\n\x60\x60\x60\n-->\n\n",
                       "<!--\n\x60\x60\x60\n--!>\n\n", "<!-- comment --!>\n\n",
                       "<details>\n<pre>\n\x60\x60\x60\n</pre>\n</details>\n\n",
                       " ", "  ", "   "]:
            with self.subTest(before=before), self.assertRaisesRegex(RuntimeError, "Unsupported expectation"):
                list(examples_from("examples.md", (before + bogus).encode()))
        for marker in ["-\t", "1.\t"]:
            text = marker + EXAMPLE.replace("\n", "\n    ").rstrip() + "\n"
            example, = examples_from("examples.md", text.encode())
            self.assertEqual(example.files, (("sample.qli", b"supplied_operation(q)\n"),))

    def test_html_blocks_and_nested_list_tabs_do_not_hide_annotations(self):
        bogus = '<!-- qlirgo-example {"id":"bad","expect":"bogus"} -->\n'
        cases = [
            '<details>\n<summary>Show</summary>\n', '<div class="note">\n',
            '<figure>\n```\n</figure>\n\n', '<p class="note">\n```\n</p>\n\n',
            '<span>\n```\n</span>\n\n', '</details>\n```\n\n',
            '- -\titem\n    ```\n    text\n    ```\n\n',
        ]
        for before in cases:
            with self.subTest(before=before):
                content = (before + bogus).encode()
                with self.assertRaisesRegex(RuntimeError, "Unsupported expectation"):
                    list(examples_from("examples.md", content))
                if bin_dir:
                    self.document.write_bytes(content)
                    parsed = invoke(bin_dir / "qlidoc", ["--example-lines", str(self.document)], {}, "qlidoc")
                    self.assertEqual(parsed["result"]["lines"], [before.count("\n") + 1])

    def test_parser_disagreement_fails_instead_of_losing_a_claim(self):
        for actual in [[], [1, 4], [2]]:
            with self.assertRaisesRegex(RuntimeError, "selection differs from qlidoc"):
                list(examples_from("examples.md", EXAMPLE.encode(), actual))
        valid = ('<details>\n<summary>Show</summary>\n' + EXAMPLE).encode()
        selected, = examples_from("examples.md", valid, [3])
        self.assertEqual(selected.id, "sample")

    def test_inline_code_with_backticks_does_not_hide_the_next_annotation(self):
        required = EXAMPLE.replace('"id":"sample"', '"id":"must-check"').replace(
            '"expect":"illustrative"', '"expect":"syntax"')
        text = "\n".join((EXAMPLE, "```example`text```", "", required))
        examples = examples_from("example.md", text.encode("utf-8"))
        self.assertEqual(
            [(example.id, example.expectation) for example in examples],
            [("sample", "illustrative"), ("must-check", "syntax")],
        )

    def test_nonbreaking_space_does_not_close_an_ordinary_fence(self):
        hidden = EXAMPLE.replace('"id":"sample"', '"id":"hidden"')
        text = "\n".join(("~~~~md", "~~~~\u00a0", hidden, "~~~~", EXAMPLE))
        example, = examples_from("example.md", text.encode("utf-8"))
        self.assertEqual(example.id, "sample")

    def test_unicode_line_separator_does_not_hide_a_required_example(self):
        hidden = EXAMPLE.replace('"sample"', '"hidden"')
        required = EXAMPLE.replace('"sample"', '"required"').replace('"illustrative"', '"check"')
        for ending in ("\n", "\r\n", "\r"):
            with self.subTest(ending=ending):
                text = "\n".join(("~~~~md", "fenced text\u2028~~~~", hidden, "~~~~", required))
                example, = examples_from("example.md", text.replace("\n", ending).encode("utf-8"))
                self.assertEqual((example.id, example.expectation), ("required", "check"))
                self.assertEqual(example.files, (("sample.qli", ("supplied_operation(q)" + ending).encode()),))

    def test_longer_closing_fence_leaves_the_next_check_example_separate(self):
        check = EXAMPLE.replace('"id":"sample"', '"id":"must-check"').replace(
            '"expect":"illustrative"', '"expect":"check"').replace(
            "supplied_operation(q)", "not a module {{{")
        for closing_fence in ("````", "  ``` \t"):
            with self.subTest(closing_fence=closing_fence):
                text = EXAMPLE.removesuffix("```\n") + closing_fence + "\n\n" + check
                fragment, required = examples_from("example.md", text.encode("utf-8"))
                self.assertEqual(fragment.files, (("sample.qli", b"supplied_operation(q)\n"),))
                self.assertEqual((required.id, required.expectation), ("must-check", "check"))
                self.assertEqual(required.files, (("sample.qli", b"not a module {{{\n"),))

    def test_unsupported_annotations_and_unsafe_paths_fail(self):
        for malformed in (EXAMPLE.replace("illustrative", "execute"), EXAMPLE.replace("sample.qli", "../sample.qli"),
                          EXAMPLE.replace('"edition":"2026",', ''), EXAMPLE.replace("```qli", "```sh"),
                          EXAMPLE.replace('"edition":"2026",', '"edition":"2026","edition":"2026",')):
            with self.subTest(annotation=malformed.splitlines()[0]), self.assertRaises(RuntimeError):
                list(examples_from("example.md", malformed.encode("utf-8")))

    def test_runnable_example_is_left_for_the_explicit_runtime_verifier(self):
        runnable = EXAMPLE.replace('"id":"sample"', '"id":"runnable"').replace(
            '"expect":"illustrative"', '"expect":"run","entry":"sample::emit","bits":"0"')
        selected, = examples_from("example.md", (runnable + "\n" + EXAMPLE).encode("utf-8"))
        self.assertEqual(selected.id, "sample")

    def test_reject_cannot_expect_a_checker_protocol_error(self):
        annotation = EXAMPLE.replace('"expect":"illustrative"', '"expect":"reject","diagnostic":"invalid_ir"')
        with self.assertRaisesRegex(RuntimeError, "can denote a checker failure"):
            list(examples_from("example.md", annotation.encode("utf-8")))

    def test_checker_selection_error_is_not_a_source_rejection(self):
        example = Example("sample", "2026", "reject", "project", (("sample.qli", b"valid source"),))
        report = {
            "command": "check",
            "diagnostics": [{"id": "project", "category": "compiler", "severity": "error",
                             "primary": None, "message": "Native checker selection failed."}],
        }
        with patch("verify_doc_examples.invoke", return_value=report), \
                self.assertRaisesRegex(RuntimeError, "Expected a compiler rejection in the example sources"):
            observe(example, None, None, {}, None)

    @patch("verify_doc_examples.annotation_inventory", return_value={"example.md": [1]})
    def test_review_binding_fails_after_the_artifact_changes(self, _inventory):
        observations = verify(self.root, ["example.md"], self.root)["examples"]
        self.assertEqual(observations["sample"]["observation"], {"status": "not_run", "reason": "illustrative"})
        review = self.root / "review.json"
        review.write_text(json.dumps({
            "version": 1, "scope": "documentation-example", "example_id": "sample",
            "subject_id": observations["sample"]["subject_id"],
            "criteria": {"id": "documentation-example", "version": 1}, "reviewer": "Test fixture",
            "identity_basis": "https://github.com/example/fixtures/pull/1#pullrequestreview-1",
            "decision": "accepted",
        }), encoding="utf-8")
        self.assertEqual(validate(review, observations)["decision"], "accepted")
        self.document.write_text(EXAMPLE + "\nChanged explanation.\n", encoding="utf-8")
        changed = verify(self.root, ["example.md"], self.root)["examples"]
        with self.assertRaisesRegex(RuntimeError, "stale"):
            validate(review, changed)

    @patch("verify_doc_examples.annotation_inventory", return_value={"example.md": [1]})
    def test_document_change_during_verification_is_rejected(self, _inventory):
        def change_document(*_args):
            self.document.write_text(EXAMPLE + "\nChanged after capture.\n", encoding="utf-8")
            return {}

        with patch("verify_doc_examples.observe", side_effect=change_document), \
                self.assertRaisesRegex(RuntimeError, "changed during verification"):
            verify(self.root, ["example.md"], self.root)

    def test_generated_markdown_is_verified_from_rendered_bytes(self):
        if bin_dir is None:
            self.skipTest("supply an explicit --bin-dir to verify generated Markdown")
        source = self.root / "source"
        source.mkdir()
        content = EXAMPLE.replace("illustrative", "syntax").replace("supplied_operation(q)", "classical fn value() -> Nat { 1 }")
        body = "\n".join(f"//! {line}" if line else "//!" for line in content.splitlines()) + "\n"
        (source / "example.qli").write_text(body + "classical fn header() -> Nat { 0 }\n", encoding="utf-8")
        output = self.root / "rendered"
        generated = invoke(bin_dir / "qlidoc", [str(source), f"--output={output}"],
                           dict(os.environ), "qlidoc")
        records = verify(output, ["modules/example.md"], bin_dir)["examples"]
        digest = next(item["sha256"] for item in generated["result"]["files"]
                      if item["path"] == "modules/example.md")
        self.assertEqual(records["sample"]["document_sha256"], digest)
        self.assertEqual(records["sample"]["observation"]["qleisli_check"],
                         {"status": "not_run", "reason": "syntax_only"})


bin_dir = None
if __name__ == "__main__":
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--bin-dir", type=Path)
    args, remaining = parser.parse_known_args()
    bin_dir = args.bin_dir.resolve() if args.bin_dir is not None else None
    unittest.main(argv=[sys.argv[0], *remaining])
