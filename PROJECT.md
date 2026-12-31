# Project Guideline

This project follows the [Git Momentum](https://www.gitmomentum.com) workflow. For workflow rules, see the [specification](https://www.gitmomentum.com/spec.html). This document defines the project-specific policies.

---

## Names

| Item | Value |
|------|-------|
| Trunk branch | `main` |
| Deployment branches | none — Hammer is released as a container image; projects deploy a pinned image version from their own infrastructure code |
| Update branch pattern | `update/<YYYYMMDD>-<short-description>` or `update/<YYYYMMDD>-<ticket-id>-<short-description>` |
| Hotfix branch pattern | not used — without deployment branches, fixes go through update branches and ship as a patch release |

The ticket-id segment is optional; the date is always required.

---

## Conventions

### Commit messages

When committing with an AI agent, use the [commit skill](.agents/skills/commit/SKILL.md), which encodes the rules below.

Squash-merge and direct-push commits to `main` MUST follow:

```
[<type>] <subject>

<optional body>
```

**Types:**

| Type | When to use |
|------|-------------|
| `feature` | New feature or user-visible enhancement (a tool, a behaviour, a configuration option). |
| `fix` | Bug fix. |
| `refactor` | Internal restructuring with no behavior change. |
| `build` | Build system, dependencies, tooling, Docker image. |
| `ci` | CI configuration. |
| `docs` | Documentation. |
| `chore` | Anything else. |

**Subject rules:**
- Imperative mood ("Add", not "Added").
- ≤ 72 characters on the first line.
- Describes what changed, not which file.

**Body:** optional, blank line above. Explains *why* and any non-obvious context.

**Example:**

```
[feature] Stop the running executions of a job

A suspended job starts nothing new, but what it had started ran on
until it was done.
```

### Version tags

When tagging with an AI agent, use the [version skill](.agents/skills/version/SKILL.md), which encodes the rules below and the major / minor / patch decision logic.

Pattern: `v<major>.<minor>.<patch>` (matched by `v[0-9]*`).

Tags are created manually by the [maintainers](MAINTAINERS.md) on release-worthy commits. Tags are the only source of truth for versions; there is no version file to bump. The version of any commit is derived with:

```
git describe --tags --candidates=100 --match='v[0-9]*' --abbrev=4
```

Pushing a tag triggers the release pipeline. It releases only a tag of exactly this form whose commit is on `main`, and only after the checks of CI passed for that commit; then it builds the image `ghcr.io/coreprocess/hammer-mcp` with the tags `<major>.<minor>.<patch>` and `<major>.<minor>` and attests where it was built. The server logs its version.

The check in the pipeline guards against a slip, such as a tag on a branch. Two settings of the repository guard further: the job that publishes the image runs in the environment `release`, whose protection rules (required reviewers, and version tags as the only refs that may deploy to it) hold that job back until they are met, and a tag ruleset lets only the [maintainers](MAINTAINERS.md) create, move or delete tags `v*`. A fork or a copy of the repository has to set both up again.

Neither setting decides who can publish an image. The environment binds only a workflow that names it, and whoever may write to the repository can add or change a workflow that publishes without it. So write access to the repository is what decides: it is given as carefully as the right to release. The settings make sure that a release does not happen by accident and not unseen, and the attestation of an image names the workflow and the ref it was built from.

A tag of an image can be moved; its digest cannot. Consuming projects pin the image by digest (`ghcr.io/coreprocess/hammer-mcp@sha256:…`) and note the version beside it.

The build itself is pinned the same way: every action in the workflows to a commit (with its version as a comment), every base image in the `Dockerfile` to a digest, pnpm to a version with its checksum in `ts/package.json`. Corepack, which fetches pnpm and checks that checksum, is pinned to a version only: Node.js no longer brings it, so npm installs it. An update changes the pin and the comment together. Dependabot proposes these updates for the actions and the base images every week ([`.github/dependabot.yml`](./.github/dependabot.yml)); when it raises the version of Node or Rust, `toolchain.env` and the files it names are raised in the same pull request.

The configuration (environment variables), the tools of the MCP server (names, inputs, results), the list for the gateway (`/list`), the app roles, the file of the state, the names of the actions and alarms in the logs and the operations the identity needs in Azure are the public contract. Breaking any of them is a major change; before version 1, a minor one.

---

## Permissions and shortcuts

| Item | Policy |
|------|--------|
| Direct push to `main` | Allowed for the [maintainers](MAINTAINERS.md). The pushed commit MUST follow the commit message convention. |
| Tags | Created and pushed by the [maintainers](MAINTAINERS.md) only. |

---

## Review

| Item | Policy |
|------|--------|
| Update PRs | One approval from a [maintainer](MAINTAINERS.md) is sufficient. |

---

## Repository layout

| Path | Holds |
|------|-------|
| `rs/` | The server (Rust, one crate): the Hammer of a tenant and the console |
| `ts/` | The web app of the console (TypeScript, pnpm) |
| `dev/` | Local operation: two pretended tenants and the console |
| `toolchain.env` | The versions of languages and tools |

Coding standards for AI agents live in [`AGENTS.md`](./AGENTS.md); reusable agent workflows are skills under [`.agents/skills/`](./.agents/skills/).

---

## Automation

### Build pipeline

[`.github/workflows/ci.yml`](./.github/workflows/ci.yml) runs on every pull request and every push to `main`: lint and tests of the server (against a pretended Azure and a pretended Entra ID) and of the web app, the tests in a browser, and an image build.

### Release pipeline

[`.github/workflows/release.yml`](./.github/workflows/release.yml) runs on every pushed version tag and publishes the image (linux/amd64) to GitHub Container Registry, with SBOM and build provenance. The publishing job waits for the environment `release`; what that does and does not protect is said under [Version tags](#version-tags).
