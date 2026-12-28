# Optional coding skills

These are the upstream revisions selected for Plunder. They live in the developer's Codex profile. Building Plunder and using the five repository skills require no external skills.

| Source | When to use it |
| --- | --- |
| [Qt](https://github.com/TheQtCompanyRnD/agent-skills/tree/6b14b705c2cda548cf7d40d0473320ffea5bb642/skills) | Use `qt-qml` and `qt-ui-design` for implementation, `qt-qml-review` and `qt-cpp-review` for review, `qt-cmake-project` for targets and resources, and `qt-qml-profiler` for performance. `qt-qml-test` and `qt-qml-test-run` focus on Qt Quick Test. Plunder currently drives QML from C++ Qt Test. |
| [Apollo](https://github.com/apollographql/skills/tree/7bb6475737811c4e20d6cee177d582b091ad44e0/skills/rust-best-practices) | Use `rust-best-practices` for ownership, errors, tests and performance in Rust. |
| [OpenAI](https://github.com/openai/skills/tree/49f948faa9258a0c61caceaf225e179651397431/skills/.curated) | Use `security-threat-model` for explicit threat modeling, `gh-fix-ci` for failing pull request checks and `gh-address-comments` for pull request reviews. The GitHub workflows need authenticated GitHub CLI access. |

## Reproduce the installation

Review the selected upstream files before installing them. Run the desired commands in Bash with Python 3 and the Codex skill installer. Each command installs into the active Codex profile. Omit paths for skills already present because the installer stops at an existing directory.

```bash
installer="${CODEX_HOME:-$HOME/.codex}/skills/.system/skill-installer/scripts/install-skill-from-github.py"
python3 "$installer" --repo TheQtCompanyRnD/agent-skills \
  --ref 6b14b705c2cda548cf7d40d0473320ffea5bb642 \
  --path skills/{qt-qml,qt-qml-review,qt-cpp-review,qt-cmake-project,qt-qml-test,qt-qml-test-run,qt-qml-profiler,qt-ui-design}
python3 "$installer" --repo apollographql/skills \
  --ref 7bb6475737811c4e20d6cee177d582b091ad44e0 \
  --path skills/rust-best-practices
python3 "$installer" --repo openai/skills \
  --ref 49f948faa9258a0c61caceaf225e179651397431 \
  --path skills/.curated/{security-threat-model,gh-fix-ci,gh-address-comments}
```
