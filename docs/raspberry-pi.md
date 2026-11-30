# Raspberry Pi 5 with Pi, OpenRouter and Telegram

Use 64-bit Raspberry Pi OS or Alpine Linux and run Octopus as its own
non-root account. Confirm that `uname -m` reports `aarch64` and that Node.js
24 or newer is an ARM64 build. Install [AppArmor process authority](linux.md).
The Telegram connector uses Python 3.
[Raspberry Pi OS downloads](https://www.raspberrypi.com/software/operating-systems/)

## Build and configure

For Alpine Linux, download `octopus-linux-alpine-aarch64` from the successful
`build-linux-alpine` Actions run for the commit you want. Extract the inner
`octopus-agent-aarch64-unknown-linux-musl.tar.gz` into a new release directory.
It contains the launcher, Node dependencies, WebUI and runtime. On Alpine,
install the host libraries and commands the bundle uses:

```sh
sudo apk add nodejs alsa-lib bash binutils ca-certificates fish libgcc libstdc++ openssl python3 sqlite-libs
```

For Raspberry Pi OS (glibc), use its [Linux build prerequisites](linux.md)
and build from the checkout on the Pi:

```sh
npm ci --prefix app
npm --prefix app run build:cli -- --target=aarch64-unknown-linux-gnu
npm --prefix app run build
```

Use the release process-authority binary from
`app/build/cli/runtime/bin/octopus-linux-process-authority` with the installer
in the Linux guide. Make sure AppArmor is active on the running kernel.
If the parser rejects the fine-grained Unix socket rule, follow the
[kernel compatibility setup](linux.md#kernels-with-coarse-unix-socket-mediation).

Keep the Home outside the release directory and pass its existing absolute
path with `--home` on upgrade. For a Home move, stop the runtime and recover
unfinished workspace operations at the original path before copying it.

In the selected Home's `.env` file, set the following variables. Give the
file mode `0600`. Replace the placeholders with your OpenRouter key, BotFather
token, and numeric Telegram user ID. For a private bot chat, use the same
numeric value as the Home chat ID.

```dotenv
OCTOPUS_PROVIDER_OPENROUTER_API_KEY=<OpenRouter key>
OCTOPUS_WEB_SEARCH_PROVIDER=openrouter
TELEGRAM_BOT_TOKEN=<BotFather token>
TELEGRAM_ALLOWED_USERS=<your numeric user ID>
TELEGRAM_HOME_CHAT=<your private chat ID>
```

If you start with a new Home, select the **Pi / OpenRouter** pack. The
example creates a Telegram project and selects a model from the installed
OpenRouter catalog:

```sh
./octopus setup --non-interactive --pack openrouter-headless \
  --workspace-name Octopus --project-name Telegram \
  --model deepseek/deepseek-v4.1-flash-1017 --effort none
```

Use the same `--home` path for every command if you select a non-default Home.
The pack prepares Home and new tasks with Web Search and includes Telegram for
explicit selection. Existing Homes can install the OpenRouter and Telegram
Applications and the Web Search Driver through the normal package interface.
If the runtime already started before you edited `.env`, use `./octopus down`
then `./octopus up` so its interfaces inherit the new values.

### Upgrade an existing OpenRouter Home

Stop the Agent Server and runtime after active turns settle. Back up the Home
before updating any packages. To start Pi with an empty conversation context,
record the last sequence in the Home's ledger while the service is stopped:

```sh
tail -n 1 "$OCTOPUS_HOME/ledger/movements.jsonl" |
  node -e 'let data=""; process.stdin.on("data", x => data += x); process.stdin.on("end", () => console.log(JSON.parse(data).seq))'
```

Set `OCTOPUS_PI_HISTORY_AFTER` to that sequence in the Home's `.env`, then
repair the OpenRouter and operator chat Applications from the new bundle.
This keeps archived transcripts available and excludes pre-upgrade conversation
items from subsequent Pi prompts.

```sh
./octopus application repair world_provider_openrouter
./octopus application repair world_operator_chat
./octopus migrate-pi
```

Use the same `--home` selection as the running service. When a deployment uses
a separately installed runtime, pass its `--bundle` path. Run
`node app/build/cli/runtime/pi/turn.mjs --doctor` from the release to verify
the bundled SDK can load.

For an existing Pi Home, stop the service, repair the Pi / OpenRouter
and Operator Chat Applications and rerun `octopus migrate-pi` to refresh
the copied provider life settings. If the Home also has the legacy Codex
Application, repair `world_provider_codex` from the new bundle. Keep the
existing history boundary and Home path.

If the release uses shared libraries outside system paths, set
`LD_LIBRARY_PATH` in the service environment to their colon-separated absolute
directories. Update these paths together with the release path on upgrades.
The Linux runtime passes the search path to native interface processes and
allows AppArmor read and memory mapping for those libraries. If the deployment
uses a relocated Node.js installation, also set `NODE_ICU_DATA` to its ICU data
directory in the service environment.
Use the packaged life executable to check the same Node launch used by a
chat turn:

```sh
runtime="$PWD/app/build/cli/runtime"
OCTOPUS_INSTALLATION_ROOT="$runtime" \
  "$runtime/local-packages/registry/interface/world_provider_openrouter/packages/bin/octopus-world-provider-openai-compatible-life" --probe-pi-runner
```

After restarting the service, run these checks as the service account. Set
`OCTOPUS_HOME` to the running Home and `OCTOPUS_AGENT_ID` to an existing Pi /
OpenRouter Agent.

```sh
./octopus --home "$OCTOPUS_HOME" status --json
test -S "$OCTOPUS_HOME/app-server-control/4e74801aa14d6986855d5743.sock"
./octopus --home "$OCTOPUS_HOME" exec --agent "$OCTOPUS_AGENT_ID" '只回一个字：好'
```

Check that `runtimeReady`, `clientReady`, and `ready` are all `true`, the
socket check exits successfully, and `exec` returns `好`. For a Home with
one Telegram connector, `ps -o pid,args | grep '[t]elegram_life.py'` should
show one worker. Send the same prompt to the configured bot to verify it
receives messages and returns a reply.

### Load approved Pi resources

Set `OCTOPUS_PI_RESOURCE_ROOT` in the Home's `.env` to an absolute,
administrator-controlled directory. Its `resources.json` lists relative
paths to the enabled files:

```json
{
  "schema_version": 1,
  "extensions": [{ "path": "extensions/workflow.mjs", "sha256": "<SHA-256 of workflow.mjs>" }],
  "skills": ["skills/workflow/SKILL.md"],
  "prompts": ["prompts/triage.md"]
}
```

Install an extension by placing a reviewed file in this directory and adding
its digest to the manifest. To disable it, add `"enabled": false`. To remove it,
delete the entry before removing the file. The next turn reads the change.
Extensions run as trusted code under the provider process authority. Pi
loads the explicit manifest resources and the instructions set in the
Pi / OpenRouter Application. Workspace files require existing Octopus grants.
