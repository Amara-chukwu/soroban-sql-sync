# Contributing to Soroban SQL Sync

Thank you for your interest in contributing to **Soroban SQL Sync**! This document outlines the process for contributing to our project.

## Before You Start

- Ensure you have [Rust](https://www.rust-lang.org/) and [PostgreSQL](https://www.postgresql.org/) installed
- Have a GitHub account and [Git](https://git-scm.com/) configured locally
- Review [ROADMAP.md](./ROADMAP.md) to understand the project phases and priorities
- Read [ARCHITECTURE.md](./ARCHITECTURE.md) for how the code fits together and which issues depend on each other

By participating you agree to follow the [Code of Conduct](./CODE_OF_CONDUCT.md).

## Get assigned first

Comment on the issue you want to work on and **wait until you are assigned before you start coding**. If you found the issue through [Drips Wave](https://www.drips.network/wave), apply there instead; Wave only credits PRs from the assigned contributor.

## Contribution Workflow

### Step 1: Fork the Project

Click the **Fork** button in the top-right corner of the repository to create your own copy.

```bash
# Clone your forked repository
git clone https://github.com/YOUR-USERNAME/soroban-sql-sync.git
cd soroban-sql-sync
```

### Step 2: Create Your Feature Branch

**Always create a new branch for your work.** This keeps your changes isolated and makes the review process smoother.

```bash
git checkout -b feature/YourFeatureName
```

**Branch naming conventions:**
- `feature/ComponentName` – New features or enhancements
- `fix/BugDescription` – Bug fixes
- `docs/DocumentationName` – Documentation updates
- `refactor/ComponentName` – Code refactoring or optimization

### Step 3: Make Your Changes

- Write clean, idiomatic Rust code
- Follow the existing code style and patterns in the repository
- Add tests for new functionality
- Update documentation as needed

### Step 4: Commit Your Changes

Write clear, descriptive commit messages with a [Conventional Commits](https://www.conventionalcommits.org) prefix:

```bash
git commit -m "feat: brief description of changes"
```

**Good commit message format:**
- Start with a prefix: `feat:`, `fix:`, `docs:`, `test:`, `ci:`, `chore:` or `refactor:`
- Be concise but descriptive
- Reference related issues if applicable: `Closes #123`

Examples:
```bash
git commit -m "feat: decode custom contract types"
git commit -m "fix: apply migrations in order"
git commit -m "docs: update README setup instructions"
```

### Step 5: Push to Your Branch

```bash
git push origin feature/YourFeatureName
```

### Step 6: Open a Pull Request

1. Navigate to the original repository on GitHub
2. Click **New Pull Request**
3. Select your branch to compare against `main`
4. Use a [Conventional Commits](https://www.conventionalcommits.org) title, e.g. `fix(ingest): page getEvents with the RPC cursor`
5. Fill in the PR template, including every item from the issue's Definition of Done
6. Link the issue with `Closes #N`
7. Submit the PR for review

## PR Guidelines

When submitting a pull request:

- **Describe what you changed** – Explain the purpose and scope of your changes
- **Link to issues** – Use `Closes #N` format to auto-close related issues
- **Include proof** – Add screenshots or test output showing your changes work
- **Keep it focused** – Avoid combining unrelated changes in a single PR
- **Test locally** – Ensure the code builds and tests pass before pushing

Example PR description:

~~~markdown
## Description
Implements XDR event decoding for custom contract events.

## Related Issue
Closes #42

## Changes
- Added decoder module in `src/ingest/decoder.rs`
- Implements XDR parsing for events
- Added unit tests for decoder functions

## Testing
Output of `cargo test` (or a screenshot)
~~~

## Code Review Process

Our maintainers will review your PR:
- We may request changes or ask clarifying questions
- Please respond promptly to feedback
- Approval requires at least one maintainer sign-off
- After approval, we'll merge your PR and credit your contribution

## Code Standards

### Rust Code
- Run `./scripts/ci-local.sh all` before pushing; it runs the same checks as CI
  (`cargo check`, `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`)
- `./scripts/ci-local.sh fix` applies formatting and clippy fixes
- Never edit an existing migration; add a new one
- Write tests for new functionality
- Add documentation comments for public APIs

### Commit Guidelines
- One logical change per commit
- Rebase and squash commits if needed before merging
- Use meaningful commit messages

## Reporting Issues

If you find a bug or have a feature request:
1. Check [existing issues](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues)
2. If not found, open a new issue with the **Standard Issue** form. It asks for the component, impact, a suggested fix and a Definition of Done.

Maintainers draft and file issues with the [issue creation playbook](./docs/ISSUE_CREATION_PLAYBOOK.md), which also sets the priority and Wave labels.

Security vulnerabilities must not be reported in public issues. Follow [SECURITY.md](./SECURITY.md) instead.

## Contribution Areas

We welcome contributions in these areas:

- **Backend (Rust)** – Core indexing logic, API endpoints, database interactions
- **Database** – Schema design, migrations, query optimization
- **Blockchain Integration** – Soroban RPC integration, event decoding
- **Documentation** – README, guides, API documentation
- **Testing** – Unit tests, integration tests, test coverage
- **DevEx** – Build scripts, CLI tooling, developer experience

See [ROADMAP.md](./ROADMAP.md) and the [open issues](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues) for current focus areas.

## Questions?

- Review existing [GitHub Issues](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues)
- Check the [Project README](./README.md)
- Ask in a comment on the related issue

---

**Thank you for contributing to Soroban SQL Sync!**
