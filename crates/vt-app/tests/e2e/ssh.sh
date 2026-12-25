# Run from the private test directory. sshd -i only reads the client's pipe.
set -eu
umask 077
test "$(id -u)" != 0
for key in host client; do
    ssh-keygen -qt ed25519 -N '' -f "$key"
done
printf 'vt-test %s\n' "$(cat host.pub)" > known
# StrictModes rejects the /tmp ancestor even when the child is private.
cat > server <<CONFIG
HostKey $PWD/host
AuthorizedKeysFile $PWD/client.pub
StrictModes no
AuthenticationMethods publickey
PasswordAuthentication no
KbdInteractiveAuthentication no
DisableForwarding yes
PermitUserRC no
ForceCommand cd $PWD && exec /bin/sh remote
CONFIG
cat > connect <<CONFIG
Host vt-test
    ProxyCommand $(command -v sshd) -i -f $PWD/server
    IdentityFile $PWD/client
    IdentityAgent none
    IdentitiesOnly yes
    BatchMode yes
    StrictHostKeyChecking yes
    UserKnownHostsFile $PWD/known
    GlobalKnownHostsFile /dev/null
CONFIG
# Supply the exact ncurses binaries from the test environment.
for tool in bwrap tput infocmp tic; do
    ln -s "$(command -v "$tool")" "$tool"
done
cat > remote <<'SH'
set -eu
exec 2>>remote.log
export HOME="$PWD" PATH="$PWD:$PATH"
unset TERMINFO TERMINFO_DIRS
limited_tput() {
    # Hide ncurses' compiled-in search directories, leaving only a basic xterm.
    set -- --ro-bind / / --dev /dev
    infocmp -D > dirs
    while IFS= read -r dir; do
        if test -d "$dir"; then set -- "$@" --tmpfs "$dir"; fi
    done < dirs
    TERMINFO="$PWD/minimal" TERMINFO_DIRS="$PWD/minimal" bwrap "$@" tput colors
}

if test "$TERM" = xterm; then
    test "$(limited_tput)" = 8
    printf 'SSH_FALLBACK\n'
    exit 0
fi
test "$TERM" = xterm-256color
infocmp xterm > xterm.src
tic -o minimal xterm.src
test "$(tput colors)" = 256
stty size > initial
stty raw -echo
tput smcup
tput clear
tput smkx
tput setaf 196
printf 'SSH_READY\033]2;ssh-ready\007'
dd bs=1 count=3 > arrow 2>/dev/null
test "$(cat arrow)" = "$(tput kcuu1)"
stty size > resized
tput sgr0
tput rmkx
tput rmcup
stty sane

status=0
limited_tput || status=$?
test "$status" = 3
printf 'SSH_MISSING\n'
SH
