# Repository Setup

Cov's Rust toolkit is on the default `main` branch. The previous default branch is preserved as `alt`.

When ready:

```sh
git status
git add .
```

Before publishing, choose a licence. Do not copy AMI-COV implementation code
without accounting for its AGPL-3.0 licence.

Suggested first release checks:

```sh
make verify
make doctor
./install.sh
```
