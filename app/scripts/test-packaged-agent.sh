#!/bin/sh
set -eu

test -f app/dist/index.html
test -d app/build/cli/runtime/registry/interface
node -e 'require.resolve("ws", { paths: ["./app"] })'
node -e 'require("./app/cli/transcript.cjs")'
app/build/cli/runtime/bin/octopus-linux-process-authority --version
runtime="$PWD/app/build/cli/runtime"
legacy="$runtime/local-packages/registry/interface/world_provider_codex/packages/octopus-provider-codex"
test -x "$legacy/life-bin/octopus-provider-opencodex-life"
test -x "$legacy/opencodex-bridge/bin/octopus-opencodex-bridge"
test -r "$runtime/bin/codex-cli-receipt.json"
OCTOPUS_INSTALLATION_ROOT="$runtime" \
    "$runtime/local-packages/registry/interface/world_provider_openrouter/packages/bin/octopus-world-provider-openai-compatible-life" --probe-pi-runner

OCTOPUS_HOME=$(mktemp -d /tmp/octopus-agent.XXXXXX)
export OCTOPUS_HOME
export OCTOPUS_CLIENT_ADMIN_USERNAME=ci OCTOPUS_CLIENT_ADMIN_SECRET=local-agent-test-password
export OCTOPUS_TURNSTILE_SITE_KEY=1x00000000000000000000AA OCTOPUS_TURNSTILE_SECRET_KEY=local-agent-test-secret

cleanup() {
    if [ -n "${agent_pid:-}" ]; then
        kill "$agent_pid" 2>/dev/null || true
        wait "$agent_pid" || true
    fi
    timeout 15 ./octopus down >/dev/null 2>&1 || true
    rm -rf -- "$OCTOPUS_HOME"
}
trap cleanup EXIT

# Probe through the Rust child launcher as well as the normal packaged runner.
probe_dir="$OCTOPUS_HOME/pi-probe"
mkdir -p "$probe_dir/pi" "$probe_dir/lib" "$probe_dir/icu"
cat > "$probe_dir/pi/turn.mjs" <<'PI_PROBE'
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
assert.equal(process.env.LD_LIBRARY_PATH, fileURLToPath(new URL("../lib", import.meta.url)));
assert.equal(process.env.NODE_ICU_DATA, fileURLToPath(new URL("../icu", import.meta.url)));
assert.equal(process.env.OCTOPUS_PI_PROBE_UNRELATED, undefined);
console.log('{"kind":"ready","engine":"pi"}');
PI_PROBE
OCTOPUS_INSTALLATION_ROOT="$probe_dir" LD_LIBRARY_PATH="$probe_dir/lib" NODE_ICU_DATA="$probe_dir/icu" \
    OCTOPUS_PI_PROBE_UNRELATED=must-not-be-inherited \
    "$runtime/local-packages/registry/interface/world_provider_openrouter/packages/bin/octopus-world-provider-openai-compatible-life" --probe-pi-runner

./octopus serve --json >"$OCTOPUS_HOME/serve.log" 2>&1 &
agent_pid=$!

attempt=0
while [ "$attempt" -lt 120 ] && kill -0 "$agent_pid" 2>/dev/null; do
    if grep -Fq '"url":"http://127.0.0.1:4180"' "$OCTOPUS_HOME/serve.log" &&
        curl -fsS --max-time 3 http://127.0.0.1:4180/ -o "$OCTOPUS_HOME/index.html" &&
        grep -iq '<html' "$OCTOPUS_HOME/index.html"; then
        printf '%s\n' 'Packaged Agent served the WebUI as the service account.'
        exit 0
    fi
    attempt=$((attempt + 1))
    sleep 1
done
cat "$OCTOPUS_HOME/serve.log"
if [ -f "$OCTOPUS_HOME/client/logs/runtime-terminal.log" ]; then
    cat "$OCTOPUS_HOME/client/logs/runtime-terminal.log"
fi
exit 1
