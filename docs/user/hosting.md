# Where your agents run

A remote connection tells you which server you are viewing. The agent's execution environment determines where commands run and which files they can use.

| Option | Who runs the work | How to use it |
| --- | --- | --- |
| Local Hexu | The backend on your computer | Start the local service and open a workspace. |
| Self-hosted remote Hexu | The backend on a machine you administer | Connect to the host over [SSH](../guides/daemon.md#connect-over-ssh-hexu-ssh) or use [device pairing](../guides/daemon.md#pair-another-device). |
| Provider-hosted job | The provider selected through an installed integration | Check the integration's account, repository access and stop controls. Availability depends on the provider. |
| Hosted Hexu server | Planned persistent managed host | Intended for workspaces that should stay available when your computer is off. |
| Hosted Hexu worker | Planned on-demand execution for an agent | Intended to add compute to a session without moving the entire server. |

## Connecting to another computer

Run `hexu status` on the machine that hosts the workspace. Check the server identity and address before connecting. On the client, select the intended host and verify the workspace before starting a terminal. A loopback address belongs to the computer making the connection. Use a tunnel to reach another machine's loopback listener.

A paired relay carries traffic to the selected service. It supplies neither a workspace nor compute. Switching the visible host does not migrate a checkout, account or running process. To stop remote work, use the stop control on its owning host or provider and confirm that it stopped. Closing a window can leave paid work running.

See [connection paths](../architecture.md#managed-host) and [CLI and hosts](cli-and-hosts.md).
