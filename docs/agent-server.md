# Agent server and WebUI

`octopus serve` starts or joins the existing Octopus runtime for one Home and
serves the built WebUI. The server keeps the Home, model credentials, policies,
and task records. The browser and the desktop connection window use the same
Home, Projects, Agents, and Tasks. Closing either client leaves submitted work
running. Stopping `serve` closes the WebUI. Use `octopus down` to stop the runtime.

For Raspberry Pi 5 ARM64 deployments with Telegram and OpenRouter, follow the
[Raspberry Pi guide](raspberry-pi.md).

## Start the server

Use the runtime build prerequisites from the [terminal guide](cli.md#build-and-open).
From the checkout on the server:

```sh
npm ci --prefix app
npm --prefix app run build:cli
npm --prefix app run build
```

For a new Home, run `./octopus setup` on the server and follow the prompts to
configure a workspace and model provider. For an existing Home, use the same
`--home /absolute/path` for setup and serve, or set `OCTOPUS_HOME`.

Create a **Managed** widget in Cloudflare Turnstile and allow the hostname
that operators open in their browser. Use the public HTTPS hostname for a
reverse proxy or `127.0.0.1` for loopback access. The Agent server needs
outbound HTTPS access to `challenges.cloudflare.com`.
[Cloudflare widget setup](https://developers.cloudflare.com/turnstile/get-started/widget-management/dashboard/)

Set these four variables in the Agent server process environment.

| Variable | Value |
| --- | --- |
| `OCTOPUS_CLIENT_ADMIN_USERNAME` | Username for the server's administrator account |
| `OCTOPUS_CLIENT_ADMIN_SECRET` | Administrator password of at least eight characters |
| `OCTOPUS_TURNSTILE_SITE_KEY` | Public site key for the Managed widget |
| `OCTOPUS_TURNSTILE_SECRET_KEY` | Private secret key for the same widget |

In Bash, you can enter the two secrets without echoing them or recording them
in shell history:

```bash
export OCTOPUS_CLIENT_ADMIN_USERNAME=operator
read -rp 'Turnstile site key: ' OCTOPUS_TURNSTILE_SITE_KEY
read -rsp 'Agent administrator password: ' OCTOPUS_CLIENT_ADMIN_SECRET
printf '\n'
read -rsp 'Turnstile secret key: ' OCTOPUS_TURNSTILE_SECRET_KEY
printf '\n'
export OCTOPUS_CLIENT_ADMIN_SECRET OCTOPUS_TURNSTILE_SITE_KEY OCTOPUS_TURNSTILE_SECRET_KEY
./octopus serve
```

Open **http://127.0.0.1:4180** in a browser. Enter the username and password
and complete the verification shown by Turnstile. The server validates the
challenge before it creates a session. Change the credentials by updating
the server environment and restarting `serve`. For another port use
`./octopus serve --port 4181`. Inspect the runtime with `./octopus status`.
[Cloudflare server-side validation](https://developers.cloudflare.com/turnstile/get-started/server-side-validation/)

### Serve from Windows

Use Windows x64, Node.js 24, Rust with the `x86_64-pc-windows-msvc`
target, and Visual Studio Build Tools with the C++ workload. From a Windows
checkout, install the Node.js dependencies and build the server:

```powershell
npm ci --prefix app
.\octopus-windows.ps1 -Action build
.\octopus-windows.ps1 setup
.\octopus-windows.ps1 -Action serve -Port 4180 -NoProcessSandbox
```

`setup` saves Agent server login settings for the selected Home. PowerShell
masks the password and Turnstile secret key and encrypts both for the current
Windows account on this computer. Run `setup` again to replace the settings.
To enter credentials for a single launch, pass `-PromptForServerCredentials`
to `serve`.

The launcher runs the native Rust runtime and Node.js server. Runtime
control uses a local Windows named pipe. With `-NoProcessSandbox`, descriptor
processes run with the Windows account's permissions. Use a regular,
non-administrator account.

For unattended startup, `serve` reads the saved credentials automatically.
Server variables use the process environment first, then saved settings,
then the selected Home's `.env`. Restrict access to `.env` to its owner.
The default Home is `$env:USERPROFILE\.octopus` unless `OCTOPUS_HOME` is set.
Use the same `-HomePath` for setup and serve if you select a separate directory.
Open `http://127.0.0.1:4180` from Windows. Use the same `-HomePath` with
`-Action status`, `-Action restart`, or `-Action down` to manage the runtime.
Press Ctrl+C in the terminal running `serve` to stop the HTTP server.

The Windows runtime distribution currently includes the system baseline.
Home setup packs, model providers and room packages still need Windows
distribution support.

## Connect from another machine

The HTTP listener binds to `127.0.0.1`. For an SSH tunnel, forward the same
port and open the loopback URL on your machine:

```sh
ssh -N -L 4180:127.0.0.1:4180 user@server
```

For a persistent HTTPS address, start `serve` with
`OCTOPUS_AGENT_PUBLIC_ORIGIN=https://agent.example.com` and route that origin
to `127.0.0.1:4180` on the server. The proxy must preserve the public
`Host` header and stream `/__octopus/events` without buffering. Both the UI
and API use the root of that same origin.

## Desktop client

### macOS

In the macOS app, choose **File → Connect to Agent Server…** and enter the
browser URL. To launch directly into server-client mode, quit Octopus and run:

```sh
open -a Octopus --args --server=https://agent.example.com
```

### Windows

Build the portable desktop client on Windows with Node.js 24:

```powershell
npm ci --prefix app
npm --prefix app run package:windows
```

Open the printed `Octopus.exe` path and enter the Agent Server address. Keep
the executable with the rest of its output directory when moving the app.
You can also launch it directly with `--server=https://agent.example.com`.
Use an HTTPS origin or a loopback HTTP address reached through an SSH tunnel.
The Windows package includes Electron and uses the runtime on the server.

### Connected workflows

You can set `OCTOPUS_AGENT_SERVER_URL` when invoking either desktop
executable. The connected client uses the WebUI and its session.

Use the connected clients for Home and Task conversations, task history and
live updates, and Project and Agent management. The administrator can install,
repair, and remove verified packages from **Applications** and **Drivers**.
Package changes apply to the server's selected Home. The package manager
checks dependencies and existing bindings before removing a provider or
other capability.

Perform interactive provider sign-in and initial setup on the server.
Use the local desktop app for desktop Extensions, native file attachment
staging, and local desktop and browser controls.

### Pi chat

Select **Pi / OpenRouter** for a new Home. The browser and connected Windows
client share the Agent Server's Pi runtime and the same chat API. Set the key
on the server. For existing Homes and approved Pi extensions, follow the
[Pi deployment guide](raspberry-pi.md#upgrade-an-existing-openrouter-home).
