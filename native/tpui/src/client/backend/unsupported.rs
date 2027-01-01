use crate::client::commands::command_error;
use crate::client::{DaemonEvent as Event, PluginNews, UiCommand as Command};

/// Finish requests that a connected backend does not implement.
pub(in crate::client) fn unsupported(cmd: Command, reason: &str) -> Option<Event> {
    let error = || reason.to_owned();
    Some(match cmd {
        Command::FetchTimeline { agent_id, .. } => Event::TimelineFailed {
            agent_id,
            reason: error(),
        },
        Command::ReadHistory { agent_id, .. } => Event::HistoryRead {
            agent_id,
            read: None,
        },
        Command::ListArchivedAgents { .. } => Event::ArchivedAgentsListed {
            list: vec![],
            is_last: true,
        },
        Command::FetchHostResources { .. } => Event::HostResourcesUnsupported(error()),
        Command::ListProviderSubagents { parent_agent_id } => Event::ProviderSubagentsListed {
            parent_agent_id,
            subagents: vec![],
            error: None,
        },
        Command::FetchProviderSubagentTimeline {
            parent_agent_id,
            subagent_id,
            ..
        } => Event::ProviderSubagentTimelineFailed {
            parent_agent_id,
            subagent_id,
            reason: error(),
        },
        Command::ListFiles { cwd, path } => Event::FileListLoaded {
            cwd,
            path: path.unwrap_or_default(),
            entries: vec![],
            error: Some(error()),
        },
        Command::FetchDiff {
            cwd,
            compare,
            epoch,
            ..
        } => Event::DiffLoaded {
            cwd,
            compare,
            epoch,
            files: vec![],
            error: Some(error()),
            complete: true,
        },
        Command::ListTerminals { cwd: None } => Event::TerminalsListed {
            cwd: None,
            terminals: vec![],
        },
        Command::ListTerminals { cwd: Some(cwd) } | Command::WatchTerminals(Some((cwd, _))) => {
            Event::TerminalsRefused {
                cwd,
                error: error(),
            }
        }
        Command::ObserveTerminal { generation, .. } => Event::TerminalEnded {
            generation,
            error: Some(error()),
        },
        Command::PluginList => Event::PluginsListed(vec![]),
        Command::PluginCatalogGet => Event::PluginCatalogLoaded(vec![]),
        Command::PluginRpcSubscribe { plugin_id, sub, .. } => Event::PluginSubscription {
            plugin_id,
            sub,
            news: PluginNews::Refused(error()),
        },
        Command::ListSchedules => Event::SchedulesFailed(error()),
        Command::SearchGithubRepos { query } => Event::GithubReposLoaded {
            query,
            found: Err(error()),
        },
        Command::DirectorySuggestions { query } => Event::DirectorySuggestionsLoaded {
            query,
            found: Err(error()),
        },
        Command::BranchSuggestions { cwd, query } => Event::BranchSuggestionsLoaded {
            cwd,
            query,
            found: Err(error()),
        },
        other => return command_error(other, reason),
    })
}
