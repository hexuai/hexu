# Forge

Review pull requests on GitHub.com and merge requests on GitLab.com from the
native Forge Tools page.

![Forge showing GitHub and GitLab repositories and five open pull requests](assets/screenshot-inbox.png)

## Set up

Set these variables in the daemon's launch environment. Supply credentials
through the service's secret injection mechanism.

| Variable | Value |
| --- | --- |
| `HEXU_FORGE_GITHUB_REPOS` | Comma-separated `owner/repository` paths |
| `HEXU_FORGE_GITHUB_TOKEN` | GitHub token with pull request read/write permission for those repositories |
| `HEXU_FORGE_GITLAB_PROJECTS` | Comma-separated `group/project` or `group/subgroup/project` paths |
| `HEXU_FORGE_GITLAB_TOKEN` | GitLab token with `api` scope and access to those projects |

The daemon uses one identity per forge. Enable this plugin on a daemon whose
users may exercise those accounts' review permissions. The plugin uses tokens
for outbound API requests. Its state file records file paths, revision SHAs,
and session links.

For a source checkout, link the plugin with
`hexu plugin add ./plugins/forge --plugin forge --link --enable`. Turn on
**Settings → Experimental → Compiled plugins**, then compile Forge in
**Settings → Plugins**. Open **Forge** under Tools or run `/forge`.

## Review

1. Select a project and an inbox state. Apply a title, author, or number
   filter to the paged results.
2. Open a change, select a file, and mark it viewed. A new revision starts a
   new viewed count. Large or binary diffs may be unavailable through the API.
3. Select a line number and post an inline comment. It publishes immediately.
4. Submit a review summary, approval, or GitHub change request. GitLab
   summaries publish as merge request notes.
5. With a session selected, choose **Link current session**. Copy the stored
   session URL to open it through the desktop deep-link handler, or find the
   session by ID in hexu.

Run the mock suite with `bun test plugins/forge` from the repository root.

## Smart Commit

Open **Smart Commit** from Forge or run `/smart-commit` in a Git workspace. Review the file groups, edit a proposed Conventional Commit subject, and confirm **Create local commit**. Forge refreshes the plan after each commit. Agents can call `forge_smart_commit_plan` and apply one reviewed group with `forge_smart_commit_apply`.

Proposals group whole files by package or related path, so review their scope before committing. Forge checks the plan against current workspace contents, commits the working-tree versions of selected files, and preserves unrelated index and working-tree changes. Review any staged and unstaged edits to a selected file together.
