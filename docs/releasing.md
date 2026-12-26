# Releasing

A release is a version tag. Pushing one runs [release.yml](../.github/workflows/release.yml), which builds the downloads, tries them, and opens a **draft** release. Nothing is public until the owner publishes the draft. Every pull request builds and tries the same downloads.

1. `version` in `Cargo.toml` is the version, `CHANGELOG.md` has a `## v<version>` section, and the README's Try it and [start.md](start.md) name it (`ci/package.sh` checks both). They land by pull request.
2. The Pidgin release that Roost needs for live feeds is published.
3. `main` is green. Tag that commit and push the tag:

   ```sh
   git tag -a v0.1.0 -m "Roost v0.1.0 (alpha)" <commit>
   git push origin v0.1.0
   ```

4. Open the draft on the releases page. Read the notes, check that both archives and `SHA256SUMS` are there, and publish it.

To undo before publishing, delete the draft and the tag (`git push origin :refs/tags/v0.1.0`).
