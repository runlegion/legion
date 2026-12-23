"""Run with Python 3.11+, Codex, Legion and Git on PATH. No live model or user profile."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[1]
PLUGIN = Path("plugins/legion-codex")
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]


class PluginTest(unittest.TestCase):
    def cmd(self, *args, cwd=None, ok=True):
        result = subprocess.run(args, cwd=cwd or self.repo, env=self.env,
                                text=True, capture_output=True, timeout=45)
        if ok:
            self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        else:
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(result.stdout)
            return result.stderr
        return result.stdout.strip()

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name).resolve()
        self.repo = root / "project"
        self.profile = root / "profile"
        self.home = root / "team" / "nested agent"
        self.home.mkdir(parents=True)
        for name in ["profile", "data", "home", "state", "bin"]:
            (root / name).mkdir()
        for name in ["codex", "node", "legion"]:
            path = shutil.which(name)
            if path:
                (root / "bin" / name).symlink_to(path)
        self.env = dict(HOME=str(root / "home"), CODEX_HOME=str(self.profile),
                        LEGION_DATA_DIR=str(root / "data"), XDG_STATE_HOME=str(root / "state"),
                        PATH=f"{root}/bin:/usr/bin:/bin")
        self.assertIsNone(shutil.which("claude", path=self.env["PATH"]))
        for path in [PLUGIN, Path(".agents/plugins")]:
            shutil.copytree(ROOT / path, self.repo / path)
        for file in ["Cargo.toml", "release.toml", "plugin/CHANGELOG.md",
                     "plugin/.claude-plugin/plugin.json", ".claude-plugin/marketplace.json",
                     "scripts/sync-version.sh"]:
            (self.repo / file).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / file, self.repo / file)
        self.cmd("git", "init", "-q")
        agents = {"edi": self.home.parent, "sanity": self.home, "legion": self.repo}
        (root / "data/watch.toml").write_text("".join(
            f'[[repos]]\nname="{name}"\nworkdir={json.dumps(str(path))}\n'
            for name, path in agents.items()))
        for name in agents:
            for domain in ["identity", "workflow"]:
                self.cmd("legion", "reflect", "--repo", name, "--domain", domain,
                         "--text", f"{name}-{domain}")
        self.cmd("codex", "plugin", "marketplace", "add", str(self.repo))
        self.install(VERSION)
        self.start = self.profile / "plugins/cache/legion-local/legion" / VERSION / "skills/start/scripts/start"

    def install(self, version):
        self.cmd("codex", "plugin", "add", "legion@legion-local")
        installed = json.loads(self.cmd("codex", "plugin", "list", "-m", "legion-local", "--json"))
        self.assertEqual([(x["name"], x["version"], x["enabled"]) for x in installed["installed"]],
                         [("legion", version, True)])

    def test_install_and_start(self):
        prompt = self.cmd("codex", "debug", "prompt-input", cwd=self.home)
        for skill in ["start", "memory", "explore", "documents"]:
            self.assertIn("legion:" + skill + ":", prompt)
        for boot in [self.cmd("bash", self.start, "sanity", cwd=self.home),
                     self.cmd("bash", self.start, "sanity", self.home)]:
            self.assertLess(boot.index("sanity-identity"), boot.index("sanity-workflow"))
            self.assertNotRegex(boot, r"(edi|legion)-(identity|workflow)")
        self.cmd("legion", "reflect", "--repo", "rookie", "--domain", "identity",
                 "--text", "rookie-identity")
        rookie = self.home.parent.parent / "rookie"
        rookie.mkdir()
        with (self.home.parents[1] / "data/watch.toml").open("a") as watch:
            watch.write(f'[[repos]]\nname="rookie"\nworkdir={json.dumps(str(rookie))}\n')
        self.assertIn("No workflow record for rookie.", self.cmd("bash", self.start, "rookie", rookie))

    def test_wrong_agent(self):
        for path in [self.repo, self.home.parent, self.profile]:
            reason = self.cmd("bash", self.start, "sanity", path, ok=False)
            self.assertIn("No identity loaded", reason)
            self.assertNotRegex(reason, r"(edi|legion)-(identity|workflow)")
        self.cmd("bash", self.start, ok=False)

    def test_checkpoint_across_processes(self):
        text = "Fixture decision " + self.home.parent.parent.name
        key = self.cmd("legion", "reflect", "--repo", "sanity", "--domain", "checkpoint",
                       "--text", text)
        for output in [self.cmd("bash", self.start, "sanity", self.home),
                       self.cmd("legion", "recall", "--repo", "sanity", "--context", text)]:
            self.assertIn(text, output)
            self.assertIn(key, output)
        for agent in ["edi", "legion"]:
            self.assertFalse(self.cmd("legion", "recall", "--repo", agent, "--domain", "checkpoint"))

    def test_compact_hooks(self):
        self.env["CODEX_THREAD_ID"] = "thread_1"
        hooks = self.start.parents[3] / "hooks"
        def run(event, session="thread_1"):
            result = subprocess.run(["bash", hooks / "compact.sh", event],
                                    input=json.dumps({"session_id": session}), cwd=self.repo,
                                    env=self.env, capture_output=True, text=True, timeout=15)
            self.assertEqual(result.returncode, 0, result.stderr)
            return json.loads(result.stdout) if result.stdout else None

        self.assertIsNone(run("before"))
        anchor = "[CHECKPOINT] restore\n" + "x" * 3000 + " final instruction"
        for text in [anchor] + [f"[COMPACT CHECKPOINT] stale fragment {i}" for i in range(9)]:
            self.cmd("legion", "reflect", "--repo", "sanity", "--domain", "checkpoint",
                     "--text", text)
        self.assertIn(anchor, self.cmd("bash", self.start, "sanity", self.home))
        self.assertIsNone(run("after", "other"))
        self.assertFalse(run("before")["continue"])
        ctx = run("after")["hookSpecificOutput"]["additionalContext"]
        for value in ("sanity-identity", "sanity-workflow", anchor, "run Legion recall and sym",
                      "Trust git over the checkpoint"):
            self.assertIn(value, ctx)
        self.assertNotIn("stale fragment", ctx)
        self.assertNotIn("legion-identity", ctx)
        bound = next((Path(self.env["XDG_STATE_HOME"]) / "legion/codex").glob("thread_1.json"))
        bound.write_text(json.dumps({"agent": "sanity", "home": str(self.home.parent)}))
        stopped = run("after")
        self.assertFalse(stopped["continue"])
        self.assertNotIn("hookSpecificOutput", stopped)

    def test_release(self):
        self.cmd("git", "add", ".")
        base = self.cmd("git", "write-tree")
        prefix, patch = VERSION.rsplit(".", 1)
        new = f"{prefix}.{int(patch) + 1}"
        for file, marker in [("Cargo.toml", f'version = "{VERSION}"'),
                             ("plugin/CHANGELOG.md", f"## {VERSION}")]:
            path = self.repo / file
            path.write_text(path.read_text().replace(marker, marker.replace(VERSION, new), 1))
        self.cmd("bash", "scripts/sync-version.sh")
        changed = self.cmd("git", "diff", "--cached", base, "--name-only").splitlines()
        targets = tomllib.loads((self.repo / "release.toml").read_text())["targets"]
        self.assertEqual(set(changed), {t["file"] for t in targets})
        for target in targets:
            value = json.loads((self.repo / target["file"]).read_text())
            for field in target["field"].split("."):
                value = value[int(field) if field.isdigit() else field]
            self.assertEqual(value, new)
        entry = json.loads((self.repo / ".claude-plugin/marketplace.json").read_text())["plugins"][0]
        self.assertEqual(entry["source"], "./plugin")
        self.assertTrue((self.repo / entry["source"] / ".claude-plugin/plugin.json").is_file())
        self.install(new)


if __name__ == "__main__":
    unittest.main()
