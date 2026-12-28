# Clash Verge Rev Custom Development Workflow

This repository is a custom fork of `clash-verge-rev`.

The goal is to keep custom work easy to review: `dev` should always look like
the latest upstream code plus only our custom commits.

## Branch Model

| Branch | Purpose |
| --- | --- |
| `dev` | Main custom branch. It contains the latest `upstream/dev` plus custom feature commits. |
| `feat/<name>` | One isolated custom feature. Examples: `feat/remove-proxy-node`, `feat/manual-windows-build`. |

Do not use a local `main` as a custom branch. `dev` is the custom line of
development.

## Sync Upstream

1. Fetch the latest upstream refs:

   ```bash
   git fetch upstream --prune
   ```

2. Create or update a local mirror branch:

   ```bash
   git branch -f upstream-dev upstream/dev
   ```

3. Rebase `dev` onto the new upstream base:

   ```bash
   git switch dev
   git rebase upstream-dev
   ```

4. Resolve conflicts by preserving upstream changes and custom behavior.

5. Push with force-with-lease:

   ```bash
   git push --force-with-lease origin dev
   ```

## Create A Feature

```bash
git switch -c feat/remove-proxy-node dev
```

Keep one feature in one branch. During CI validation, it is fine to add commits
such as:

```text
feat(proxy): add the initial implementation
fix(proxy): resolve a compile error found by CI
fix(proxy): resolve a test failure found by CI
```

When the branch is ready to join `dev`, squash the feature work into one commit
before merging. Do this through the remote GitHub Actions build as well when the
feature affects CI-triggered packages:

```bash
git switch feat/remove-proxy-node
git reset --soft dev
git commit -m "feat(proxy): add the feature"
```

If the branch has already been pushed remotely and a build still needs to run,
force-push it with lease:

```bash
git push --force-with-lease origin feat/remove-proxy-node
```

Run or re-run the required CI checks after squashing. Once the squashed branch
passes, merge it into `dev`:

```bash
git switch dev
git merge --ff-only feat/remove-proxy-node
git branch -d feat/remove-proxy-node
```

## Review Custom Changes

After syncing upstream, the only custom changes should be visible above
`upstream/dev`:

```bash
git log --oneline upstream/dev..dev
git diff --stat upstream/dev..dev
```

Do not create merge commits from upstream. Rebase is the preferred sync
mechanism.

## Release Flow

1. Commit code and push `dev`.
2. Update the custom version to the next number, for example `2.6.1-custom.2`.
3. Create an annotated tag:

   ```bash
   git tag -a v2.6.1-custom.2 -m "Release v2.6.1-custom.2"
   git push origin v2.6.1-custom.2
   ```

4. Trigger the remote Windows build:

   ```bash
   gh workflow run build-windows.yml \
     --repo Haremend/clash-verge-rev-custom \
     --ref dev \
     -f release_tag=v2.6.1-custom.2 \
     -f release_name="Clash Verge Rev v2.6.1-custom.2" \
     -f prerelease=true
   ```

5. Watch the run:

   ```bash
   gh run watch <run-id> --repo Haremend/clash-verge-rev-custom --exit-status
   ```

Always use GitHub Actions for compilation and packaging. Do not build locally
unless the local machine has a full Rust/Tauri toolchain.
