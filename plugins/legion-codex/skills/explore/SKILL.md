---
name: explore
description: Explore a Legion-indexed codebase using SCIP to locate definitions, trace callers and understand implementation decisions.
---

Use the requested repo or resolve it with legion repo resolve --cwd "$PWD". Recall the design context first. Check legion index REPO --status --banner and compare the revision reported by sym with the checkout under review.

Use legion sym tree --repo REPO for the inventory and legion sym list --repo REPO --kind trait or --file PATH to narrow it. Use legion sym def NAME, refs NAME, hover NAME and impl NAME with --repo REPO. Cross-check empty impl results with refs. For prose and configuration use legion sym etc find-content --help to choose the right arguments.

Read the relevant source lines to check behavior. When the index is unavailable or covers another revision, say so and inspect the requested revision directly. Cite file and line evidence. Never refresh a different worktree's index to answer a query.
