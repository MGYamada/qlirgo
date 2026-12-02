"""Validate documentation review records against current example observations."""

import json
import re

from verify_release import require, unique_object


REVIEW_URL = re.compile(
    r"https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+/pull/[1-9][0-9]*"
    r"#pullrequestreview-[1-9][0-9]*"
)


def validate(path, examples):
    require(not path.is_symlink() and path.is_file(), f"Expected a regular review file: {path}")
    review = json.loads(path.read_bytes(), object_pairs_hook=unique_object)
    fields = {"version", "scope", "example_id", "subject_id", "criteria", "reviewer",
              "identity_basis", "decision"}
    require(type(review) is dict and set(review) == fields and type(review["version"]) is int
            and review["version"] == 1 and review["scope"] == "documentation-example",
            f"Unsupported review record: {path}")
    criteria = review["criteria"]
    require(type(criteria) is dict and set(criteria) == {"id", "version"} and
            criteria["id"] == "documentation-example" and type(criteria["version"]) is int
            and criteria["version"] == 1, f"Unsupported review criteria: {path}")
    reviewer = review["reviewer"]
    reference = review["identity_basis"]
    require(isinstance(reviewer, str) and reviewer.strip() == reviewer and reviewer and
            reviewer.isprintable() and isinstance(reference, str) and REVIEW_URL.fullmatch(reference),
            f"Review requires a named reviewer and a GitHub pull request review reference: {path}")
    require(review["decision"] in ("accepted", "changes-requested"), f"Invalid review decision: {path}")
    example_id = review["example_id"]
    require(isinstance(example_id, str) and example_id in examples and
            examples[example_id]["subject_id"] == review["subject_id"],
            f"Review subject is stale or does not identify a selected example: {path}")
    return review
