---
name: documents
description: Review a Legion requirement or specification against intent, acceptance criteria, proof branches and the checked-out implementation.
---

Use `legion document list --surface SURFACE --json` and `legion document view ID --json`. Decode the JSON string in payload. Report the document ID, outer revision, status and archival state. Use `--archived` for archived listings. If the requested revision differs from the stored one, report the mismatch before drawing conclusions.

Trace each material claim to its source. Use the explore skill to locate relevant symbols with Legion sym on the implementation branch. Check the indexed revision against the checkout. Read proof assertions at the cited revision separately, using `git show REV:PATH` without switching branches. Compare each criterion with its scenario. Ask what could pass while violating intent.

Cite the proof commit and the implementation symbol with file and line. Distinguish tested proposals from shipped behavior and say which tests you ran. A review does not authorize edits, acceptance or gate records.
