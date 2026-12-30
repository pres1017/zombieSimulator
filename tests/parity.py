"""The exact comparisons with the Python engine: left out unless ZSIM_PARITY=1 asks for them.

Python is a reference for intent, not a specification (docs/rust-migration-priorities.md), so the checks
of a pull request do not spend their time on it. What a scene itself expects is checked either way.
"""
import os

import pytest

ON = os.environ.get("ZSIM_PARITY") == "1"
only = pytest.mark.skipif(not ON, reason="an exact comparison with Python (ZSIM_PARITY=1 runs it)")
