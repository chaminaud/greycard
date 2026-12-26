# §1059. Dependabot reads the SignPath action too (2026-12-25) (2026-12-26)

For GitHub Actions, Dependabot's `/` means `.github/workflows` and an
`action.yml` at the root of the repository, nothing deeper. Our one
composite action, `.github/actions/signpath`, was never read, so its
pins of `actions/upload-artifact` and of the SignPath Action would
have stayed behind when the workflows' pins moved.

`.github/dependabot.yml` now lists both folders. The composite is
listed by name, not by a glob, because it is the only one; a second
composite needs its own line.

Dependabot handles each listed folder on its own, so an
`upload-artifact` release opens two pull requests, one for the
workflows and one for the composite. A group would make them one. It
is left out here: the ask was that the composite be watched.
