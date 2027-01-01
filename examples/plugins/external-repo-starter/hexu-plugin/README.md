# Plugin for an external tool

Copy this folder into your tool repository as `hexu-plugin/`. Set your own manifest ID and replace the fixed `git --version` probe with your tool's version or health command. The daemon runs the probe, so install your tool on the daemon's PATH.

Install the folder directly for local development. From the root of your tool checkout:

```bash
paseo plugin install "$PWD/hexu-plugin"
```

Once the folder is in a GitHub repository, replace `owner/tool` with your repository and pin a release ref:

```bash
paseo plugin install github:owner/tool:hexu-plugin --ref v1.0.0
```

Open **Tools → Tool Status** in hexu after compiling. **Check again** runs the probe again. Manager can read the cached result with `tool.status` or refresh it with `tool.refresh`. Both return availability and version. The server keeps raw stdout, stderr, and process errors out of the response.

Follow the [authoring guide](../../../../docs/guides/writing-plugins.md) for settings, compilation, and verification.
