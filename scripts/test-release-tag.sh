#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

bash -n scripts/validate-release-tag.sh
bash -n scripts/test-release-tag.sh
python3 - <<'PYTHON'
import os
from pathlib import Path
import subprocess
import tempfile


def run(script, env):
    return subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", script],
                          env=env, capture_output=True, text=True)


validator = "scripts/validate-release-tag.sh"
valid = ["triterm-v0.0.0", "triterm-v0.18.0", "triterm-v1.2.3", "triterm-v10.200.3000"]
invalid = ["", "v1.2.3", "triterm-v1.2", "triterm-v1.2.3.4", "triterm-v01.2.3",
           "triterm-v1.02.3", "triterm-v1.2.03", "triterm-v1.2.3-dev.2",
           "triterm-v1.2.3-rc.1", "triterm-v1.2.3+build", "triterm-v-1.2.3",
           "triterm-v1.a.3", " triterm-v1.2.3", "triterm-v1.2.3 ",
           "triterm-v1.2.3\n", "triterm-v1.2.3$(exit 42)"]
for tag in valid + invalid:
    result = subprocess.run(["bash", validator, tag], capture_output=True, text=True)
    if tag in valid:
        assert result.returncode == 0 and result.stdout == tag.removeprefix("triterm-v") + "\n", result
    else:
        assert result.returncode != 0 and result.stdout == "", (tag, result)
for args in ([], ["triterm-v1.2.3", "extra"]):
    result = subprocess.run(["bash", validator, *args], capture_output=True, text=True)
    assert result.returncode != 0 and result.stdout == "", result
print(f"PASS validator: {len(valid)} valid, {len(invalid)} invalid, 2 argument-count fixtures")

# Extract the actual workflow run blocks without adding a YAML dependency.
workflow = Path(".github/workflows/release.yml").read_text()
lines = workflow.splitlines()
def step_script(name):
    start = lines.index("      - name: " + name)
    run_start = lines.index("        run: |", start) + 1
    end = run_start
    while end < len(lines) and (lines[end].startswith("          ") or not lines[end]):
        end += 1
    return "\n".join(line[10:] for line in lines[run_start:end]) + "\n"

validate = step_script("Validate stable release tag")
publish = step_script("Publish GitHub release")
assert workflow.index("uses: actions/checkout@") < workflow.index("name: Validate stable release tag")
assert workflow.index("name: Validate stable release tag") < workflow.index("name: Install build dependencies")
assert "RELEASE_VERSION: ${{ steps.release.outputs.version }}" in workflow
assert "--prerelease" not in publish
for script in (validate, publish):
    assert subprocess.run(["bash", "-n"], input=script, text=True).returncode == 0

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    mock = root / "gh"
    mock.write_text("#!/bin/bash\nset -euo pipefail\nprintf '%s\\n' \"$@\" > \"$MOCK_ARGS\"\nexit \"${MOCK_EXIT:-0}\"\n")
    mock.chmod(0o755)
    env = dict(os.environ, PATH=tmp + os.pathsep + os.environ["PATH"],
               GITHUB_OUTPUT=str(root / "output"), MOCK_ARGS=str(root / "args"),
               GITHUB_REF_NAME="triterm-v1.2.3", GITHUB_REPOSITORY="tri2b/terminal")
    result = run(validate, env)
    assert result.returncode == 0, result
    assert (root / "output").read_text() == "version=1.2.3\n"
    env["RELEASE_VERSION"] = (root / "output").read_text().strip().split("=", 1)[1]
    result = run(publish, env)
    assert result.returncode == 0, result
    expected = ["release", "create", "triterm-v1.2.3", "target/release/osx/Triterm.dmg",
                "--repo", "tri2b/terminal", "--title", "Triterm 1.2.3", "--notes",
                "Triterm 1.2.3. Universal macOS installer (Apple Silicon and Intel). The app is ad-hoc signed; macOS may require opening it through Privacy & Security.",
                "--verify-tag"]
    assert (root / "args").read_text().splitlines() == expected
    env["MOCK_EXIT"] = "1"  # gh create rejects an existing release.
    result = run(publish, env)
    assert result.returncode == 1, result
    assert (root / "args").read_text().splitlines() == expected
    for tag in invalid:
        (root / "output").write_text("")
        (root / "args").unlink(missing_ok=True)
        env["GITHUB_REF_NAME"] = tag
        result = run(validate + publish, env)
        assert result.returncode != 0 and not (root / "args").exists(), (tag, result)
        assert (root / "output").read_text() == ""
print("PASS workflow: early validation, output wiring, shell syntax, exact gh arguments, duplicate failure, invalid tags never publish")
PYTHON
