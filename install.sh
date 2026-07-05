#!/usr/bin/env bash
# fable5-mcp グローバルインストーラ
#   1. バイナリをビルド(未ビルド時のみ)
#   2. /fable5 スキルを ~/.claude/skills/ へ設置(バイナリ絶対パスを注入)
#   3. fable5 MCP サーバーを Claude Code の user スコープに登録
# 実行後は、どのフォルダで Claude Code を開いても /fable5 と mcp__fable5__* が使えます。
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="$REPO_DIR/target/release/fable5-mcp"
SKILL_SRC="$REPO_DIR/.claude/skills/fable5"
SKILL_DST="$HOME/.claude/skills/fable5"

# 1. build
if [ ! -x "$BIN" ]; then
  echo "==> cargo build --release"
  (cd "$REPO_DIR" && cargo build --release)
fi
[ -x "$BIN" ] || { echo "ERROR: $BIN が見つかりません" >&2; exit 1; }

# 2. skill → user scope (~/.claude/skills/)。相対パス参照を絶対パスに差し替え
echo "==> スキルを $SKILL_DST へ設置"
mkdir -p "$HOME/.claude/skills"
rm -rf "$SKILL_DST"
cp -R "$SKILL_SRC" "$SKILL_DST"
sed "s|\./target/release/fable5-mcp|$BIN|g" "$SKILL_SRC/SKILL.md" > "$SKILL_DST/SKILL.md"

# 3. MCP server → user scope
if command -v claude >/dev/null 2>&1; then
  echo "==> fable5 MCP を user スコープで登録"
  claude mcp remove fable5 --scope user >/dev/null 2>&1 || true
  claude mcp add fable5 --scope user -- "$BIN"
else
  echo "NOTE: claude CLI が見つからないため MCP 登録をスキップしました。手動で:"
  echo "  claude mcp add fable5 --scope user -- $BIN"
fi

echo ""
echo "✅ 完了: 新しい Claude Code セッションなら、どのフォルダでも /fable5 が使えます。"
echo "   スキル : $SKILL_DST/SKILL.md"
echo "   バイナリ: $BIN"
