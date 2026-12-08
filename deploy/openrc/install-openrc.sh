#!/bin/sh
set -eu

if [ "$(id -u)" -ne 0 ] || [ "$#" -lt 2 ] || [ "$#" -gt 4 ]; then
    printf '%s\n' 'Usage: sudo sh deploy/openrc/install-openrc.sh /absolute/release/dir /absolute/home/dir [user] [service-name]' >&2
    exit 2
fi

release_dir=$1
home_dir=$2
service_user=${3:-octopus}
service_name=${4:-octopus}

case "$release_dir" in
    /*) ;;
    *) printf '%s\n' 'Release directory must be an absolute path.' >&2; exit 2 ;;
esac
case "$home_dir" in
    /*) ;;
    *) printf '%s\n' 'Home directory must be an absolute path.' >&2; exit 2 ;;
esac
test -x "$release_dir/octopus"

if ! command -v rc-service >/dev/null 2>&1 || ! command -v rc-update >/dev/null 2>&1; then
    printf '%s\n' 'OpenRC (rc-service / rc-update) was not found on this host.' >&2
    exit 1
fi

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
service_group=$(id -gn -- "$service_user")

install -d -o "$service_user" -g "$service_group" -m 0700 "$home_dir"
install -d -o "$service_user" -g "$service_group" -m 0750 /var/log/octopus

install -o root -g root -m 0755 "$script_dir/octopus.openrc" "/etc/init.d/$service_name"
if [ ! -f "/etc/conf.d/$service_name" ]; then
    install -d -o root -g root -m 0755 /etc/conf.d
    sed \
        -e "s|^OCTOPUS_USER=.*|OCTOPUS_USER=\"$service_user\"|" \
        -e "s|^OCTOPUS_GROUP=.*|OCTOPUS_GROUP=\"$service_group\"|" \
        -e "s|^OCTOPUS_RELEASE_DIR=.*|OCTOPUS_RELEASE_DIR=\"$release_dir\"|" \
        -e "s|^OCTOPUS_HOME=.*|OCTOPUS_HOME=\"$home_dir\"|" \
        "$script_dir/octopus.confd" > "/etc/conf.d/$service_name"
    chown root:root "/etc/conf.d/$service_name"
    chmod 0644 "/etc/conf.d/$service_name"
fi

rc-update add "$service_name" default
printf 'Installed OpenRC service %s (release=%s, home=%s, user=%s).\n' "$service_name" "$release_dir" "$home_dir" "$service_user"
printf 'Configure %s/.env (mode 0600), then start with: rc-service %s start\n' "$home_dir" "$service_name"
