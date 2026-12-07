#!/bin/sh
set -eu

ZHERMEX_HOME="${ZHERMEX_HOME:-/data}"
ZHERMEX_USER="${ZHERMEX_USER:-zhermex}"

log() {
	printf '[entrypoint] %s\n' "$*" >&2
}

# Collecte les paquets Debian demandés via :
#   - ZHERMEX_APT_PACKAGES      : liste séparée par espaces et/ou virgules
#   - ZHERMEX_APT_PACKAGES_FILE : un paquet par ligne ('#' pour les commentaires)
requested_apt_packages() {
	packages=""

	if [ -n "${ZHERMEX_APT_PACKAGES:-}" ]; then
		packages="$(printf '%s' "${ZHERMEX_APT_PACKAGES}" | tr ',' ' ')"
	fi

	apt_file="${ZHERMEX_APT_PACKAGES_FILE:-}"
	if [ -n "${apt_file}" ] && [ -f "${apt_file}" ]; then
		from_file="$(sed -e 's/#.*$//' -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' "${apt_file}" | tr '\n' ' ')"
		packages="${packages} ${from_file}"
	fi

	printf '%s' "${packages}" | tr -s '[:space:]' ' ' | sed -e 's/^ *//' -e 's/ *$//'
}

# Installe les paquets système avant l'abandon des privilèges. Le marqueur vit
# dans la couche du conteneur (pas dans /data) : un simple restart le conserve,
# une recréation depuis l'image le réinitialise et réinstalle les paquets.
install_apt_packages() {
	packages="$(requested_apt_packages)"
	[ -n "${packages}" ] || return 0

	marker_dir="/var/lib/zhermex"
	marker="${marker_dir}/apt-packages.sha256"
	fingerprint="$(printf '%s' "${packages}" | sha256sum | awk '{print $1}')"

	if [ -f "${marker}" ] && [ "$(cat "${marker}")" = "${fingerprint}" ]; then
		log "apt packages already installed: ${packages}"
		return 0
	fi

	log "installing apt packages: ${packages}"
	export DEBIAN_FRONTEND=noninteractive
	apt-get update
	# shellcheck disable=SC2086
	apt-get install -y --no-install-recommends ${packages}
	rm -rf /var/lib/apt/lists/*
	mkdir -p "${marker_dir}"
	printf '%s' "${fingerprint}" >"${marker}"
	log "apt packages installed"
}

# Phase privilégiée opt-in : démarrer le conteneur en root (`user: "0:0"`) pour
# installer des paquets, puis se ré-exécuter en tant que zhermex (UID/GID 1000).
# Le serveur zhermex ne tourne donc jamais en root.
if [ "$(id -u)" -eq 0 ]; then
	install_apt_packages

	target_uid="$(id -u "${ZHERMEX_USER}")"
	target_gid="$(id -g "${ZHERMEX_USER}")"
	export HOME="/home/${ZHERMEX_USER}"
	export ZHERMEX_PRIVILEGES_DROPPED=1
	log "dropping privileges to ${ZHERMEX_USER} (${target_uid}:${target_gid})"
	exec setpriv --reuid="${target_uid}" --regid="${target_gid}" --init-groups "$0" "$@"
fi

if [ -n "${ZHERMEX_APT_PACKAGES:-}${ZHERMEX_APT_PACKAGES_FILE:-}" ] &&
	[ "${ZHERMEX_PRIVILEGES_DROPPED:-}" != "1" ]; then
	log "warning: ZHERMEX_APT_PACKAGES(_FILE) is set but the container is not running as root"
	log "warning: start it with user: \"0:0\" (privileges are dropped after installation)"
fi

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
		tools="$(printf '%s' "${ZHERMEX_TOOLS}" | tr ',' ' ')"
		# shellcheck disable=SC2086
		mise use --yes --path "${env_mise_file}" ${tools}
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

# Collecte les paquets npm demandés via :
#   - ZHERMEX_BUN_PACKAGES      : liste séparée par espaces et/ou virgules
#   - ZHERMEX_BUN_PACKAGES_FILE : un paquet par ligne ('#' pour les commentaires)
requested_bun_packages() {
	packages=""

	if [ -n "${ZHERMEX_BUN_PACKAGES:-}" ]; then
		packages="$(printf '%s' "${ZHERMEX_BUN_PACKAGES}" | tr ',' ' ')"
	fi

	bun_file="${ZHERMEX_BUN_PACKAGES_FILE:-}"
	if [ -n "${bun_file}" ] && [ -f "${bun_file}" ]; then
		from_file="$(sed -e 's/#.*$//' -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' "${bun_file}" | tr '\n' ' ')"
		packages="${packages} ${from_file}"
	fi

	printf '%s' "${packages}" | tr -s '[:space:]' ' ' | sed -e 's/^ *//' -e 's/ *$//'
}

# Vérifie qu'un fichier est un binaire ELF natif exécutable, sans dépendre de
# `file` : magic ELF (7f 45 4c 46) sur les 4 premiers octets.
is_elf_binary() {
	[ -f "$1" ] && [ -x "$1" ] || return 1
	[ "$(od -An -tx1 -N4 "$1" | tr -d ' \n')" = "7f454c46" ]
}

# Exécute bun via mise si une config mise existe (bun installé via
# ZHERMEX_TOOLS / mise.toml), sinon bun directement depuis le PATH.
bun_cmd() {
	if has_mise_config && mise exec -- bun --version >/dev/null 2>&1; then
		mise exec -- bun "$@"
	elif command -v bun >/dev/null 2>&1; then
		bun "$@"
	else
		return 1
	fi
}

prepend_tools_path() {
	# mise exec ne place en tête du PATH que ses propres shims : tools/bin
	# reste accessible pour bladebro, donsetch, karakeep-mcp, etc.
	case ":${PATH}:" in
	*":${tools_dir}/bin:"*) ;;
	*) PATH="${tools_dir}/bin:${PATH}" ;;
	esac
	export PATH
}

# Installe les paquets npm déclarés dans ${ZHERMEX_BUN_TOOLS_DIR} (persisté sur
# /data par défaut) via bun, puis lie chaque entrée de node_modules/.bin dans
# tools/bin : binaire ELF natif si disponible (élimine les wrappers bunx ET
# node), sinon lien vers le shim JS standard (élimine seulement bunx).
# Un fingerprint (paquets + arch) permet de sauter l'installation au boot.
sync_bun_packages() {
	tools_dir="${ZHERMEX_BUN_TOOLS_DIR:-${ZHERMEX_HOME}/tools}"
	packages="$(requested_bun_packages)"

	if [ -d "${tools_dir}/bin" ]; then
		prepend_tools_path
	fi
	[ -n "${packages}" ] || return 0

	if ! bun_cmd --version >/dev/null 2>&1; then
		log "warning: bun is not available (add it via ZHERMEX_TOOLS or a mise.toml), skipping bun packages: ${packages}"
		return 0
	fi

	fingerprint="$(printf '%s' "${packages}|$(uname -m)" | sha256sum | awk '{print $1}')"
	marker="${tools_dir}/.bun-packages.sha256"
	if [ -f "${marker}" ] && [ "$(cat "${marker}")" = "${fingerprint}" ] &&
		[ -d "${tools_dir}/node_modules" ] && [ -d "${tools_dir}/bin" ]; then
		log "bun packages already installed: ${packages}"
		return 0
	fi

	log "installing bun packages: ${packages}"
	mkdir -p "${tools_dir}"
	# package.json minimal réécrit à chaque sync : retirer un paquet de
	# ZHERMEX_BUN_PACKAGES le supprime déclarativement au prochain démarrage.
	printf '{"name":"zhermex-tools","private":true}\n' >"${tools_dir}/package.json"
	# shellcheck disable=SC2086
	bun_cmd add --cwd "${tools_dir}" ${packages}

	arch="$(uname -m)"
	case "${arch}" in
	x86_64) arch="x64" ;;
	aarch64 | arm64) arch="arm64" ;;
	esac

	rm -rf "${tools_dir:?}/bin"
	mkdir -p "${tools_dir}/bin"
	for f in "${tools_dir}"/node_modules/.bin/*; do
		[ -e "$f" ] || continue
		name="$(basename "$f")"
		candidate=""
		for c in \
			"${tools_dir}/node_modules/${name}-linux-${arch}/${name}" \
			"${tools_dir}/node_modules/${name}/binaries/${name}"; do
			if is_elf_binary "$c"; then
				candidate="$c"
				break
			fi
		done
		if [ -n "${candidate}" ]; then
			ln -sfn "${candidate}" "${tools_dir}/bin/${name}"
			log "linked native binary: ${name} -> ${candidate}"
		else
			ln -sfn "$f" "${tools_dir}/bin/${name}"
		fi
	done

	printf '%s' "${fingerprint}" >"${marker}"
	prepend_tools_path
	log "bun packages installed"
}

if [ "$is_serve" -eq 1 ]; then
	if sync_mise_tools; then
		sync_bun_packages
		exec mise exec -- /usr/local/bin/zhermex "$@"
	fi
	sync_bun_packages
fi

exec /usr/local/bin/zhermex "$@"
