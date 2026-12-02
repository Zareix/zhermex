#!/bin/sh
set -eu

ZHERMEX_HOME="${ZHERMEX_HOME:-/data}"
MISE_CONFIG_DIR="${MISE_CONFIG_DIR:-${HOME:-/home/zhermex}/.config/mise}"
MISE_TRUSTED_CONFIG_PATHS="${MISE_TRUSTED_CONFIG_PATHS:-${ZHERMEX_HOME}}"

if [ -n "${ZHERMEX_MISE_CONFIG:-}" ]; then
    MISE_TRUSTED_CONFIG_PATHS="${MISE_TRUSTED_CONFIG_PATHS}:${ZHERMEX_MISE_CONFIG}"
fi

export ZHERMEX_HOME MISE_CONFIG_DIR MISE_TRUSTED_CONFIG_PATHS

is_serve=0
for arg in "$@"; do
    case "$arg" in
        serve)
            is_serve=1
            break
            ;;
    esac
done

has_mise_config() {
    if [ -f "${MISE_CONFIG_DIR}/config.toml" ]; then
        return 0
    fi
    for f in "${MISE_CONFIG_DIR}/conf.d/"*.toml; do
        if [ -e "$f" ]; then
            return 0
        fi
    done
    return 1
}

sync_mise_tools() {
    mkdir -p "${MISE_CONFIG_DIR}/conf.d"

    user_mise_config="${ZHERMEX_MISE_CONFIG:-${ZHERMEX_HOME}/mise.toml}"
    user_mise_link="${MISE_CONFIG_DIR}/conf.d/10-user.toml"
    if [ -f "${user_mise_config}" ]; then
        ln -sfn "${user_mise_config}" "${user_mise_link}"
    else
        rm -f "${user_mise_link}"
    fi

    env_mise_file="${MISE_CONFIG_DIR}/conf.d/20-env-tools.toml"
    if [ -n "${ZHERMEX_TOOLS:-}" ]; then
        rm -f "${env_mise_file}"
        # shellcheck disable=SC2086
        mise use --yes --path "${env_mise_file}" $(printf '%s' "${ZHERMEX_TOOLS}" | tr ',' ' ')
    else
        rm -f "${env_mise_file}"
    fi

    if has_mise_config; then
        mise install --yes
        mise reshim
        return 0
    fi

    return 1
}

if [ "$is_serve" -eq 1 ]; then
    if sync_mise_tools; then
        exec mise exec -- /usr/local/bin/zhermex "$@"
    fi
fi

exec /usr/local/bin/zhermex "$@"
