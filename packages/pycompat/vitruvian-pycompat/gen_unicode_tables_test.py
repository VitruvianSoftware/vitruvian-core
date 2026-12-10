# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
"""src/unicode_tables.rs is what gen_unicode_tables.py writes today."""

import os

import gen_unicode_tables


def test_committed_tables_are_current():
    with open(gen_unicode_tables.OUT, encoding="utf-8") as f:
        committed = f.read()
    assert committed == gen_unicode_tables.render(), (
        "src/unicode_tables.rs is out of date: "
        "bazel run //packages/pycompat/vitruvian-pycompat:gen_unicode_tables"
    )


def test_writes_next_to_its_sources():
    assert gen_unicode_tables.OUT.endswith(os.path.join("src", "unicode_tables.rs"))
