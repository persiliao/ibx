#!/usr/bin/env bash
#
# Guard the Linux compatibility guarantees of the release artifacts:
#
#   * *-linux-gnu  binaries must not require a glibc newer than LINUX_GLIBC,
#     otherwise they fail to start on older distros with
#     "version `GLIBC_2.xx' not found (required by ibx)".
#   * *-linux-musl binaries must be fully static (no libc dependency at all).
#
# Usage:
#   tools/check-linux.sh [binary ...]      # defaults to the make build outputs
#   LINUX_GLIBC=2.28 tools/check-linux.sh  # override the glibc baseline

set -euo pipefail

LINUX_GLIBC="${LINUX_GLIBC:-2.17}"
OBJDUMP="${OBJDUMP:-objdump}"

bins=("$@")
if [ ${#bins[@]} -eq 0 ]; then
  bins=(
    target/x86_64-unknown-linux-gnu/release/ibx
    target/aarch64-unknown-linux-gnu/release/ibx
    target/x86_64-unknown-linux-musl/release/ibx
    target/aarch64-unknown-linux-musl/release/ibx
  )
fi

if ! command -v "$OBJDUMP" >/dev/null 2>&1; then
  echo "check-linux: 'objdump' not found (set OBJDUMP, e.g. to greadelf)" >&2
  exit 1
fi

status=0
for bin in "${bins[@]}"; do
  if [ ! -f "$bin" ]; then
    echo "FAIL $bin does not exist" >&2
    status=1
    continue
  fi

  case "$bin" in
  *-linux-gnu*)
    # Highest GLIBC_* symbol version the binary imports ("0" when static).
    need="$("$OBJDUMP" -T "$bin" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' |
      sed 's/^GLIBC_//' | sort -V | tail -1 || true)"
    need="${need:-0}"
    newest="$(printf '%s\n%s\n' "$need" "$LINUX_GLIBC" | sort -V | tail -1)"
    if [ "$newest" != "$LINUX_GLIBC" ]; then
      echo "FAIL $bin needs glibc >= $need, baseline is $LINUX_GLIBC" >&2
      status=1
    else
      echo "OK   $bin needs glibc >= $need (baseline $LINUX_GLIBC)"
    fi
    ;;
  *)
    if "$OBJDUMP" -x "$bin" 2>/dev/null | grep -qE 'NEEDED|INTERP'; then
      echo "FAIL $bin is dynamically linked, musl builds must be static" >&2
      status=1
    else
      echo "OK   $bin is statically linked (no libc dependency)"
    fi
    ;;
  esac
done

exit $status
