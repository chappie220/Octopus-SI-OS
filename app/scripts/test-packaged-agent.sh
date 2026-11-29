#!/bin/sh
set -eu

test -f app/dist/index.html
test -d app/build/cli/runtime/registry/interface
node -e 'require.resolve("ws", { paths: ["./app"] })'
node -e 'require("./app/cli/transcript.cjs")'
app/build/cli/runtime/bin/octopus-linux-process-authority --version

OCTOPUS_HOME=$(mktemp -d /tmp/octopus-agent.XXXXXX)
export OCTOPUS_HOME
export OCTOPUS_CLIENT_ADMIN_USERNAME=ci OCTOPUS_CLIENT_ADMIN_SECRET=local-agent-test-password
export OCTOPUS_TURNSTILE_SITE_KEY=1x00000000000000000000AA OCTOPUS_TURNSTILE_SECRET_KEY=local-agent-test-secret

./octopus serve --json >"$OCTOPUS_HOME/serve.log" 2>&1 &
agent_pid=$!
cleanup() {
    kill "$agent_pid" 2>/dev/null || true
    wait "$agent_pid" || true
    timeout 15 ./octopus down >/dev/null 2>&1 || true
    rm -rf -- "$OCTOPUS_HOME"
}
trap cleanup EXIT

attempt=0
while [ "$attempt" -lt 120 ] && kill -0 "$agent_pid" 2>/dev/null; do
    if grep -Fq '"url":"http://127.0.0.1:4180"' "$OCTOPUS_HOME/serve.log" &&
        curl -fsS --max-time 3 http://127.0.0.1:4180/ -o "$OCTOPUS_HOME/index.html" &&
        grep -iq '<html' "$OCTOPUS_HOME/index.html"; then
        printf '%s\n' 'Packaged Agent reached ready and served the WebUI.'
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
