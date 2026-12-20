"""檢查 Markdown 文件與原始碼中指向不存在本機檔案或錨點的連結。

掃描根目錄 README.md、AGENTS.md、CLAUDE.md、GEMINI.md（存在者）與 docs 遞迴所有 .md，抽出
Markdown 連結與圖片目標（略過 fenced code、inline code 與 HTML 註解）；
另掃 src、crates、scripts、tools、.github 內原始碼文字中的 `docs/….md`
與 `docs/….md#錨點` 引用。檢查本機目標是否存在；指向 Markdown 的
`#錨點` 須對上目標的 `<a id>`／`<a name>` 或 GitHub 標題 slug。輸出 JSON
與 TSV 報表。工具只做文字與路徑檢查：不執行文件裡的命令、只讀 root 內
Markdown 目標以收集錨點、不連網。

用法:
    python scripts/check_doc_links.py --root . \
        --output-dir target/verification/doc-links

退出碼: 0 沒有 broken；1 至少一條 broken；2 輸入／解碼／寫入失敗。
只使用 Python 標準函式庫。
"""

from __future__ import annotations

import argparse
import csv
import io
import json
import os
import re
import sys
import tempfile
import unicodedata
import urllib.parse
import urllib.request
from pathlib import Path

SCHEMA_VERSION = 1
JSON_NAME = 'doc-links.json'
TSV_NAME = 'doc-links.tsv'

# 狀態分類。external／external_local／anchor_unchecked／unsupported 都不算
# 成功解析的本機連結，不令退出碼為 1。anchor_unchecked 只用於目標存在但
# 不是 Markdown 檔（目錄、原始碼等）的 fragment。
OK = 'ok'
BROKEN = 'broken'
EXTERNAL = 'external'
EXTERNAL_LOCAL = 'external_local'
ANCHOR_UNCHECKED = 'anchor_unchecked'
UNSUPPORTED = 'unsupported'
STATUS_ORDER = (OK, BROKEN, EXTERNAL, EXTERNAL_LOCAL, ANCHOR_UNCHECKED,
                UNSUPPORTED)

SCHEME_RE = re.compile(r'^([A-Za-z][A-Za-z0-9+.\-]*):')
FENCE_OPEN_RE = re.compile(r'^ {0,3}(`{3,}|~{3,})(.*)$')
DEF_RE = re.compile(r'^ {0,3}\[([^\[\]]+)\]:[ \t]*(.*)$')
BACKTICK_RUN_RE = re.compile(r'`+')

# CommonMark 可反斜線逸出的 ASCII 標點；其他字元前的反斜線保留原樣。
PUNCTUATION = set("!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~")

# 錨點：ATX 標題（setext 標題不支援）與顯式 <a id／name>。
MARKDOWN_SUFFIXES = ('.md', '.markdown')
HEADING_RE = re.compile(r'^( {0,3}#{1,6})(?:[ \t]|$)')
CLOSING_HASHES_RE = re.compile(r'(?:^|[ \t]+)#+[ \t]*$')
HTML_ANCHOR_RE = re.compile(r'<a\s[^>]*?\b(?:id|name)\s*=\s*(["\'])(.*?)\1',
                            re.IGNORECASE)
LINK_TEXT_RE = re.compile(r'!?\[([^\]]*)\]\([^)]*\)')
HTML_TAG_RE = re.compile(r'<[^>]+>')

# 原始碼中的根目錄相對文件引用：`docs/x.md` 或 `docs/x.md#anchor`。
# 錨點只取字母數字、底線與連字號，句末的 `.`、`。` 等不併入。
SOURCE_DIRS = ('src', 'crates', 'scripts', 'tools', '.github')
SOURCE_SUFFIXES = frozenset({'.rs', '.py', '.sh', '.ps1', '.toml', '.yml',
                             '.yaml', '.wgsl', '.txt'})
SKIP_DIR_NAMES = frozenset({'target', 'node_modules', '__pycache__', '.git'})
# 本工具及其測試以合成的 docs/a.md 等路徑當說明或 fixture 字串，不是真實引用。
SOURCE_EXCLUDE = frozenset({'scripts/check_doc_links.py',
                            'scripts/test_check_doc_links.py'})
SOURCE_REF_RE = re.compile(
    r'(?<![\w./\\-])(docs/[\w./-]*?\.md)(?:#([\w-]+))?(?![\w/])')


class DocLinksError(Exception):
    """輸入／解碼／輸出錯誤；main 轉為 stderr 訊息與退出碼 2。"""


# ---------------------------------------------------------------------------
# 行內降噪：fenced code、inline code、HTML 註解都以等長空白遮掉，
# 保留換行與位置，行號不因移除內容而偏移。
# ---------------------------------------------------------------------------

def unescape(text: str) -> str:
    """拿掉 ASCII 標點前的反斜線；其他反斜線保留（與 CommonMark 一致）。"""
    out = []
    i = 0
    while i < len(text):
        ch = text[i]
        if ch == '\\' and i + 1 < len(text) and text[i + 1] in PUNCTUATION:
            out.append(text[i + 1])
            i += 2
        else:
            out.append(ch)
            i += 1
    return ''.join(out)


def mask_code_spans(line: str) -> str:
    """把成對 inline code 換成等長空白。

    連續 N 個反引號配對後面正好 N 個的連續；落單的連續視為文字保留。
    """
    chars = list(line)
    runs = [(m.start(), m.end()) for m in BACKTICK_RUN_RE.finditer(line)]
    i = 0
    while i < len(runs):
        start, end = runs[i]
        n = end - start
        j = i + 1
        while j < len(runs) and runs[j][1] - runs[j][0] != n:
            j += 1
        if j < len(runs):
            for k in range(start, runs[j][1]):
                chars[k] = ' '
            i = j + 1
        else:
            i += 1
    return ''.join(chars)


def mask_html_comments(line: str) -> tuple[str, bool]:
    """把本行的 HTML 註解換成等長空白。

    回傳 (遮罩後字串, 是否進入跨行註解)。未閉合的 `<!--` 遮到行尾。
    """
    chars = list(line)
    i = 0
    while True:
        begin = line.find('<!--', i)
        if begin == -1:
            break
        end = line.find('-->', begin + 4)
        if end == -1:
            for k in range(begin, len(chars)):
                chars[k] = ' '
            return ''.join(chars), True
        for k in range(begin, end + 3):
            chars[k] = ' '
        i = end + 3
    return ''.join(chars), False


def mask_lines(lines: list[str]) -> list[str]:
    """逐行遮掉 fenced code、inline code 與 HTML 註解。

    回傳與輸入等長的清單；fence 至少三個反引號或波浪線，結尾 fence 必須
    同類且長度足夠。跨行註解優先於 inline code，避免註解內的反引號跨過
    `-->` 配對。
    """
    masked_lines = []
    fence_char = None
    fence_len = 0
    in_comment = False
    for line in lines:
        if fence_char is not None:
            masked_lines.append(' ' * len(line))
            stripped = line.lstrip(' ')
            if (stripped.startswith(fence_char * fence_len)
                    and all(ch in (fence_char, ' ', '\t') for ch in stripped)):
                fence_char = None
            continue
        if in_comment:
            end = line.find('-->')
            if end == -1:
                masked_lines.append(' ' * len(line))
                continue
            prefix = ' ' * (end + 3)
            rest = line[end + 3:]
            rest_masked = mask_code_spans(rest)
            rest_masked, in_comment = mask_html_comments(rest_masked)
            masked_lines.append(prefix + rest_masked)
            continue
        masked = mask_code_spans(line)
        masked, in_comment = mask_html_comments(masked)
        m = FENCE_OPEN_RE.match(masked)
        if m:
            run = m.group(1)
            ch = run[0]
            rest = m.group(2)
            if ch == '`' and '`' in rest:
                masked_lines.append(masked)  # info string 含反引號，不是 fence
            else:
                fence_char = ch
                fence_len = len(run)
                masked_lines.append(' ' * len(masked))
            continue
        masked_lines.append(masked)
    return masked_lines


# ---------------------------------------------------------------------------
# 連結語法：inline 與 reference。
# ---------------------------------------------------------------------------

def find_closing_bracket(text: str, open_idx: int) -> int:
    """text[open_idx] 必須是 '['；回傳配對 ']' 的索引，找不到回傳 -1。

    允許巢狀平衡括號與反斜線逸出。
    """
    depth = 0
    i = open_idx
    while i < len(text):
        ch = text[i]
        if ch == '\\':
            i += 2
            continue
        if ch == '[':
            depth += 1
        elif ch == ']':
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return -1


def parse_title_and_close(text: str, i: int) -> tuple[int, str | None]:
    """目的地之後：略過空白、可有引號或括號 title，必須以 ')' 結束。

    回傳 (結束索引, 錯誤訊息或 None)。
    """
    n = len(text)
    while i < n and text[i] in ' \t':
        i += 1
    if i >= n:
        return n, "unclosed inline link (missing ')')"
    ch = text[i]
    if ch == ')':
        return i + 1, None
    if ch in '"\'':
        quote = ch
        j = i + 1
        while j < n and text[j] != quote:
            if text[j] == '\\':
                j += 1
            j += 1
        if j >= n:
            return n, 'unterminated link title'
        j += 1
        while j < n and text[j] in ' \t':
            j += 1
        if j < n and text[j] == ')':
            return j + 1, None
        return n, 'junk after link title'
    if ch == '(':
        depth = 0
        j = i
        while j < n:
            cj = text[j]
            if cj == '\\':
                j += 2
                continue
            if cj == '(':
                depth += 1
            elif cj == ')':
                depth -= 1
                if depth == 0:
                    j += 1
                    while j < n and text[j] in ' \t':
                        j += 1
                    if j < n and text[j] == ')':
                        return j + 1, None
                    return n, 'junk after link title'
            j += 1
        return n, 'unterminated link title'
    return n, 'unexpected text after link destination'


def parse_inline_dest(text: str, paren_idx: int) -> tuple[int, str | None, str | None]:
    """解析 inline 連結的 (...) 目的地。text[paren_idx] 必須是 '('。

    支援 <含空白路徑>、平衡括號、反斜線逸出與引號 title。
    回傳 (結束索引, 目的地或 None, 錯誤訊息或 None)。
    """
    n = len(text)
    i = paren_idx + 1
    while i < n and text[i] in ' \t':
        i += 1
    if i < n and text[i] == '<':
        j = i + 1
        buf = []
        closed = False
        while j < n:
            ch = text[j]
            if ch == '\\' and j + 1 < n:
                buf.append(text[j + 1])
                j += 2
                continue
            if ch == '>':
                closed = True
                j += 1
                break
            if ch == '<':
                break
            buf.append(ch)
            j += 1
        if not closed:
            return n, None, 'unterminated angle-bracket destination'
        end, err = parse_title_and_close(text, j)
        if err:
            return n, None, err
        return end, unescape(''.join(buf)), None
    depth = 0
    j = i
    buf = []
    closed_at = -1
    while j < n:
        ch = text[j]
        if ch == '\\' and j + 1 < n:
            buf.append(ch)
            buf.append(text[j + 1])
            j += 2
            continue
        if ch in ' \t':
            break
        if ch == '(':
            depth += 1
        elif ch == ')':
            if depth == 0:
                closed_at = j
                break
            depth -= 1
        buf.append(ch)
        j += 1
    if closed_at >= 0:
        return closed_at + 1, unescape(''.join(buf)), None
    if depth > 0:
        return n, None, 'unbalanced parentheses in destination'
    if j >= n:
        return n, None, "unclosed inline link (missing ')')"
    end, err = parse_title_and_close(text, j)
    if err:
        return n, None, err
    return end, unescape(''.join(buf)), None


def scan_line_links(masked: str) -> list[tuple[int, str, str, str | None, str | None]]:
    """在遮罩後的一行裡找出連結，回傳依欄位排序的清單。

    每項為 (col, syntax, target, ref_id, error)：
    syntax 是 inline／image／reference／image_reference；ref_id 只有
    reference 使用時有值；error 只有語法解析失敗時有值（target 為空）。
    簡寫 reference（`[id]`）不視為連結，屬已知語法限制。
    """
    results: list[tuple[int, str, str, str | None, str | None]] = []
    n = len(masked)

    def scan(lo: int, hi: int) -> None:
        i = lo
        while i < hi:
            ch = masked[i]
            if ch == '\\':
                i += 2
                continue
            if ch == '[' or (ch == '!' and i + 1 < n and masked[i + 1] == '['):
                is_image = ch == '!'
                open_idx = i + 1 if is_image else i
                if open_idx >= n or masked[open_idx] != '[':
                    i += 1
                    continue
                close_idx = find_closing_bracket(masked, open_idx)
                if close_idx == -1 or close_idx >= hi:
                    i = open_idx + 1
                    continue
                after = close_idx + 1
                if after < n and masked[after] == '(':
                    syntax = 'image' if is_image else 'inline'
                    end, dest, err = parse_inline_dest(masked, after)
                    if err is None:
                        results.append((i, syntax, dest, None, None))  # type: ignore[arg-type]  # dest is a str whenever err is None
                        scan(open_idx + 1, close_idx)
                        i = end
                    else:
                        results.append((i, syntax, '', None, err))
                        i = after + 1
                    continue
                if after < n and masked[after] == '[':
                    ref_close = find_closing_bracket(masked, after)
                    if ref_close != -1:
                        label = masked[after + 1:ref_close]
                        if label.strip() == '':
                            ref_id = masked[open_idx + 1:close_idx]
                        else:
                            ref_id = label
                        syntax = 'image_reference' if is_image else 'reference'
                        results.append((i, syntax, ref_id, ref_id, None))
                        scan(open_idx + 1, close_idx)
                        i = ref_close + 1
                        continue
                # 不是連結：掃內部，讓巢狀或後續連結仍被找到。
                i = open_idx + 1
                continue
            i += 1

    scan(0, n)
    results.sort(key=lambda item: item[0])
    return results


def _is_title(text: str) -> bool:
    """reference 定義剩下的部分是否只是一個引號或括號 title。"""
    if len(text) >= 2 and text[0] in '"\'':
        quote = text[0]
        i = 1
        while i < len(text):
            if text[i] == '\\':
                i += 2
                continue
            if text[i] == quote:
                return i == len(text) - 1
            i += 1
        return False
    if len(text) >= 2 and text[0] == '(' and text[-1] == ')':
        depth = 0
        i = 0
        while i < len(text):
            if text[i] == '\\':
                i += 2
                continue
            if text[i] == '(':
                depth += 1
            elif text[i] == ')':
                depth -= 1
                if depth == 0:
                    return i == len(text) - 1
            i += 1
        return False
    return False


def parse_definition(masked: str) -> tuple[str, str] | None:
    """解析行首的 reference 定義 `[id]: target "title"`。

    目的地必須在同一行（<角度> 或裸字，裸字不可含未平衡括號）；
    剩餘部分只能是 title 或空。不符者回傳 None（該行視為普通文字）。
    """
    m = DEF_RE.match(masked)
    if not m:
        return None
    label = m.group(1)
    rest = m.group(2).strip()
    if rest.startswith('<'):
        j = 1
        buf = []
        closed = False
        while j < len(rest):
            ch = rest[j]
            if ch == '\\' and j + 1 < len(rest):
                buf.append(rest[j + 1])
                j += 2
                continue
            if ch == '>':
                closed = True
                j += 1
                break
            if ch == '<':
                return None
            buf.append(ch)
            j += 1
        if not closed:
            return None
        dest = unescape(''.join(buf))
        remainder = rest[j:]
    else:
        j = 0
        while j < len(rest) and rest[j] not in ' \t':
            j += 1
        raw = rest[:j]
        if not raw:
            return None
        depth = 0
        k = 0
        balanced = True
        while k < len(raw):
            if raw[k] == '\\':
                k += 2
                continue
            if raw[k] == '(':
                depth += 1
            elif raw[k] == ')':
                depth -= 1
                if depth < 0:
                    balanced = False
                    break
            k += 1
        if not balanced or depth != 0:
            return None
        dest = unescape(raw)
        remainder = rest[j:]
    remainder = remainder.strip()
    if remainder and not _is_title(remainder):
        return None
    return label, dest


def normalize_label(label: str) -> str:
    """reference id 比對用：大小寫不敏感、內部空白折疊。"""
    return ' '.join(label.split()).casefold()


# ---------------------------------------------------------------------------
# 錨點收集：GitHub 標題 slug 與顯式 <a id／name>。
# ---------------------------------------------------------------------------

def heading_slug(text: str) -> str:
    """GitHub 風格標題 slug：取顯示文字、小寫、去標點、空白換連字號。

    連結與圖片只留文字，HTML 標籤與反引號移除；保留字母、組合記號、
    數字、連接標點（底線）、空白與連字號。
    """
    text = CLOSING_HASHES_RE.sub('', text.strip())
    text = LINK_TEXT_RE.sub(r'\1', text)
    text = HTML_TAG_RE.sub('', text)
    text = text.replace('`', '')
    kept = []
    for ch in text.lower():
        category = unicodedata.category(ch)
        if ch in ' -' or category[0] in 'LMN' or category == 'Pc':
            kept.append(ch)
    return ''.join(kept).replace(' ', '-')


def document_anchors(text: str) -> frozenset[str]:
    """回傳文件可用的錨點集合；fenced code、inline code 與註解內不算。

    重複標題依 GitHub 規則加 `-1`、`-2` 後綴。遮罩保持等長，標題文字取
    原行 `#` 序列之後的全部內容（不能取遮罩行的內容起點：開頭的 inline
    code 遮成空白後會被當成前導空白略過），反引號內的字仍進入 slug。
    """
    lines = [ln[:-1] if ln.endswith('\r') else ln for ln in text.split('\n')]
    masked = mask_lines(lines)
    anchors = set()
    seen: dict[str, int] = {}
    for original, line in zip(lines, masked):
        for m in HTML_ANCHOR_RE.finditer(line):
            anchors.add(m.group(2))
        heading = HEADING_RE.match(line)
        if heading is None:
            continue
        slug = heading_slug(original[heading.end(1):])
        if not slug:
            continue
        count = seen.get(slug, 0)
        seen[slug] = count + 1
        anchors.add(slug if count == 0 else f'{slug}-{count}')
    return frozenset(anchors)


class AnchorIndex:
    """以 resolve 後路徑快取各 Markdown 目標的錨點；每次執行新建一份。"""

    def __init__(self) -> None:
        self._cache: dict[Path, frozenset[str]] = {}

    def seed(self, path: Path, text: str) -> None:
        """掃描中的文件直接用已讀入的文字，不重讀磁碟。"""
        self._cache[path] = document_anchors(text)

    def get(self, path: Path) -> frozenset[str]:
        if path not in self._cache:
            self._cache[path] = document_anchors(read_document(path))
        return self._cache[path]


def check_fragment(resolved: Path, rel: str, fragment: str,
                   anchors: AnchorIndex) -> tuple[str, str | None, str]:
    """目標是存在的 Markdown 檔：fragment 須是它的錨點之一。"""
    try:
        name = urllib.parse.unquote(fragment, errors='strict')
    except UnicodeDecodeError:
        return UNSUPPORTED, rel, 'invalid percent-encoding in fragment'
    if name == '':
        return OK, rel, 'target exists'
    if name in anchors.get(resolved):
        return OK, rel, 'target exists; anchor found'
    return BROKEN, rel, f"anchor '#{name}' not found in target"


# ---------------------------------------------------------------------------
# 路徑分類。只對 root 內的目標檢查存在性；root 外不深入讀取。
# ---------------------------------------------------------------------------

def classify_target(raw: str, source_rel: Path, root: Path,
                    anchors: AnchorIndex | None = None) -> tuple[str, str | None, str]:
    """把連結目標分類，回傳 (status, 本機目標或 None, reason)。

    root 必須是已 resolve 的絕對路徑。先分開 fragment／query，再 URL
    percent decode；相對路徑以來源文件的資料夾為基準。`#錨點` 對照
    anchors（未給則臨時建一份，不跨呼叫快取）。
    """
    if anchors is None:
        anchors = AnchorIndex()
    target = raw
    if target == '':
        return UNSUPPORTED, None, 'empty link target'
    if target.startswith('~'):
        return UNSUPPORTED, None, 'home-relative path is not supported'
    fragment = None
    if '#' in target:
        target, fragment = target.split('#', 1)
    if '?' in target:
        target, _query = target.split('?', 1)
    if target == '':
        return check_fragment((root / source_rel).resolve(strict=False),
                              source_rel.as_posix(), fragment or '', anchors)

    m = SCHEME_RE.match(target)
    if m and not (len(m.group(1)) == 1 and os.name == 'nt'):
        scheme = m.group(1).lower()
        if scheme == 'file':
            return classify_file_url(target, fragment, root, anchors)
        return EXTERNAL, None, f"external scheme '{m.group(1)}:'; not checked"

    try:
        target = urllib.parse.unquote(target, errors='strict')
    except UnicodeDecodeError:
        return UNSUPPORTED, None, 'invalid percent-encoding (not valid UTF-8)'

    if target.startswith('//'):
        return EXTERNAL, None, "scheme-less URL '//host/...'; not checked"
    if target.startswith('\\\\'):
        return EXTERNAL_LOCAL, None, 'UNC network path; outside the scan root'

    path = Path(target)
    if path.drive and not path.root:
        return UNSUPPORTED, None, 'drive-relative path is not supported'
    return check_local_path(path, fragment, source_rel, root, anchors)


def classify_file_url(target: str, fragment: str | None, root: Path,
                      anchors: AnchorIndex) -> tuple[str, str | None, str]:
    """file:///C:/... URL：轉成本機路徑後比照一般路徑檢查。"""
    parts = urllib.parse.urlsplit(target)
    if parts.netloc not in ('', 'localhost'):
        return (EXTERNAL_LOCAL, None,
                'file URL with a network host; outside the scan root')
    if parts.path == '':
        return UNSUPPORTED, None, 'file URL without a path'
    try:
        urllib.parse.unquote(parts.path, errors='strict')
    except UnicodeDecodeError:
        return UNSUPPORTED, None, 'invalid percent-encoding in file URL'
    path = Path(urllib.request.url2pathname(parts.path))
    return check_local_path(path, fragment, None, root, anchors)


def check_local_path(path: Path, fragment: str | None, source_rel: Path | None,
                     root: Path, anchors: AnchorIndex) -> tuple[str, str | None, str]:
    """以來源文件資料夾為基準 join、resolve，再判斷存在與否。

    絕對路徑由 pathlib 的平台語義決定（join 時自然取代基準）。resolve
    後不在 root 內的目標標 external_local，不檢查存在性，也不把 root 外
    的檔案當成 missing。存在的 Markdown 檔再核對 fragment；其他存在的
    目標帶 fragment 時標 anchor_unchecked。
    """
    if source_rel is not None:
        candidate = root / source_rel.parent / path
    else:
        candidate = path
    try:
        resolved = candidate.resolve(strict=False)
        # Compare resolved with resolved: a root reached through a junction,
        # symlink or alternate drive spelling must still contain its own files.
        resolved_root = root.resolve(strict=False)
    except (OSError, ValueError):
        return UNSUPPORTED, None, 'path could not be resolved'
    try:
        resolved.relative_to(resolved_root)
    except ValueError:
        return (EXTERNAL_LOCAL, str(resolved),
                'local path outside the scan root; existence not checked')
    rel = resolved.relative_to(resolved_root).as_posix()
    if resolved.exists():
        if not fragment:
            return OK, rel, 'target exists'
        if resolved.is_file() and resolved.suffix.lower() in MARKDOWN_SUFFIXES:
            return check_fragment(resolved, rel, fragment, anchors)
        return (ANCHOR_UNCHECKED, rel,
                'target exists; fragment not verified for non-Markdown target')
    reason = 'target does not exist'
    if fragment:
        reason += '; fragment ignored'
    return BROKEN, rel, reason


# ---------------------------------------------------------------------------
# 單一文件掃描與報表。
# ---------------------------------------------------------------------------

def make_entry(rel: Path, line_no: int, syntax: str, raw_target: str,
               classified: tuple[str, str | None, str], ref: str | None) -> dict:
    status, local_target, reason = classified
    return {
        'source': rel.as_posix(),
        'line': line_no,
        'syntax': syntax,
        'raw_target': raw_target,
        'local_target': local_target,
        'status': status,
        'reason': reason,
        'ref': ref,
    }


def scan_document(rel: Path, text: str, root: Path,
                  anchors: AnchorIndex | None = None) -> list[dict]:
    """掃單一文件，回傳依行號與出現順序排列的連結條目。

    兩輪進行：先收集 reference 定義（定義可在使用之後，第一個優先），
    再逐行找 inline 連結與 reference 使用。定義本身的目標也是一條連結。
    """
    if anchors is None:
        anchors = AnchorIndex()
    anchors.seed((root / rel).resolve(strict=False), text)
    lines = [ln[:-1] if ln.endswith('\r') else ln for ln in text.split('\n')]
    masked = mask_lines(lines)

    definitions: dict[str, str] = {}
    def_by_line: dict[int, tuple[str, str]] = {}
    for idx, line in enumerate(masked):
        parsed = parse_definition(line)
        if parsed is None:
            continue
        label, raw_target = parsed
        def_by_line[idx + 1] = (label, raw_target)
        key = normalize_label(label)
        if key not in definitions:
            definitions[key] = raw_target

    entries = []
    for idx, line in enumerate(masked):
        line_no = idx + 1
        if line_no in def_by_line:
            label, raw_target = def_by_line[line_no]
            entries.append(make_entry(rel, line_no, 'definition', raw_target,
                                      classify_target(raw_target, rel, root,
                                                      anchors),
                                      label))
            continue
        for _col, syntax, target, ref_id, err in scan_line_links(line):
            if err is not None:
                entries.append(make_entry(rel, line_no, syntax, '',
                                          (UNSUPPORTED, None, err), None))
                continue
            if ref_id is not None:
                key = normalize_label(ref_id)
                if key in definitions:
                    resolved = definitions[key]
                    entries.append(make_entry(
                        rel, line_no, syntax, resolved,
                        classify_target(resolved, rel, root, anchors),
                        ref_id))
                else:
                    entries.append(make_entry(
                        rel, line_no, syntax, ref_id,
                        (UNSUPPORTED, None,
                         f'no reference definition for [{ref_id}]'), ref_id))
                continue
            entries.append(make_entry(rel, line_no, syntax, target,
                                      classify_target(target, rel, root,
                                                      anchors), None))
    return entries


def scan_source(rel: Path, text: str, root: Path,
                anchors: AnchorIndex) -> list[dict]:
    """掃原始碼文字裡的 `docs/….md[#錨點]`；路徑一律相對 root。"""
    entries = []
    for idx, line in enumerate(text.split('\n')):
        for m in SOURCE_REF_RE.finditer(line):
            path, fragment = m.group(1), m.group(2)
            raw = path if fragment is None else f'{path}#{fragment}'
            entries.append(make_entry(
                rel, idx + 1, 'source_reference', raw,
                check_local_path(root / path, fragment, None, root, anchors),
                None))
    return entries


def collect_documents(root: Path) -> list[Path]:
    """回傳要掃描的文件相對路徑，依 root 相對路徑排序。

    根目錄 README.md、AGENTS.md、CLAUDE.md、GEMINI.md（存在者）與 docs 遞迴所有 .md；
    不掃 target、game-data、Git 或壓縮包。
    """
    docs = []
    for name in ('AGENTS.md', 'CLAUDE.md', 'GEMINI.md', 'README.md'):
        if (root / name).is_file():
            docs.append(Path(name))
    docs_dir = root / 'docs'
    if docs_dir.is_dir():
        for path in docs_dir.rglob('*'):
            if path.is_file() and path.suffix.lower() == '.md':
                docs.append(path.relative_to(root))
    docs.sort(key=lambda p: p.as_posix())
    return docs


def collect_sources(root: Path) -> list[Path]:
    """回傳要掃 `docs/` 引用的原始碼相對路徑，依 root 相對路徑排序。

    只看 SOURCE_DIRS 下 SOURCE_SUFFIXES 的檔案；略過 target、
    node_modules 等產物資料夾與 SOURCE_EXCLUDE。
    """
    sources = []
    for name in SOURCE_DIRS:
        base = root / name
        if not base.is_dir():
            continue
        for dirpath, dirnames, filenames in os.walk(base):
            dirnames[:] = [d for d in dirnames if d not in SKIP_DIR_NAMES]
            for filename in filenames:
                path = Path(dirpath) / filename
                if path.suffix.lower() not in SOURCE_SUFFIXES:
                    continue
                rel = path.relative_to(root)
                if rel.as_posix() not in SOURCE_EXCLUDE:
                    sources.append(rel)
    sources.sort(key=lambda p: p.as_posix())
    return sources


def read_document(path: Path) -> str:
    """讀 UTF-8（允許 BOM）；解碼失敗直接報錯，不忽略字元。"""
    try:
        data = path.read_bytes()
    except OSError as exc:
        raise DocLinksError(f'cannot read {path}: {exc}') from exc
    try:
        return data.decode('utf-8-sig')
    except UnicodeDecodeError as exc:
        raise DocLinksError(f'invalid UTF-8 in {path}: {exc}') from exc


def build_report(root_display: str, docs: list[Path],
                 entries: list[dict]) -> dict:
    counts = {status: 0 for status in STATUS_ORDER}
    for entry in entries:
        counts[entry['status']] += 1
    return {
        'schema_version': SCHEMA_VERSION,
        'root': root_display,
        'documents_scanned': len(docs),
        'documents': [p.as_posix() for p in docs],
        'counts': {'total': len(entries),
                   **{status: counts[status] for status in STATUS_ORDER}},
        'links': entries,
    }


TSV_COLUMNS = ('source', 'line', 'syntax', 'raw_target', 'local_target',
               'status', 'reason', 'ref')


def report_tsv_text(entries: list[dict]) -> str:
    """用 csv 模組產生 TSV；欄位內的 tab 與引號會被正確處理。"""
    buf = io.StringIO()
    writer = csv.writer(buf, delimiter='\t', lineterminator='\n')
    writer.writerow(TSV_COLUMNS)
    for entry in entries:
        writer.writerow([
            entry['source'],
            entry['line'],
            entry['syntax'],
            entry['raw_target'],
            '' if entry['local_target'] is None else entry['local_target'],
            entry['status'],
            entry['reason'],
            '' if entry['ref'] is None else entry['ref'],
        ])
    return buf.getvalue()


def write_reports(output_dir: Path, report: dict) -> None:
    """暫存檔加 os.replace 寫報表；任何一步失敗不留半套輸出。"""
    json_text = json.dumps(report, ensure_ascii=False, indent=2) + '\n'
    tsv_text = report_tsv_text(report['links'])
    output_dir.mkdir(parents=True, exist_ok=True)
    tmp_paths = []
    try:
        for _name, text in ((JSON_NAME, json_text), (TSV_NAME, tsv_text)):
            fd, tmp = tempfile.mkstemp(dir=output_dir,
                                       prefix='.doc-links-', suffix='.tmp')
            tmp_paths.append(tmp)
            with os.fdopen(fd, 'w', encoding='utf-8', newline='\n') as fh:
                fh.write(text)
        os.replace(tmp_paths[0], output_dir / JSON_NAME)
        os.replace(tmp_paths[1], output_dir / TSV_NAME)
        tmp_paths = []
    finally:
        for tmp in tmp_paths:
            try:
                os.unlink(tmp)
            except OSError:
                pass


def remove_stale_reports(output_dir: Path) -> None:
    """失敗時移除舊報表，避免殘留看似本次成功的輸出。"""
    for name in (JSON_NAME, TSV_NAME):
        try:
            (output_dir / name).unlink()
        except OSError:
            pass


def run(root_arg: str, output_arg: str) -> int:
    root = Path(root_arg)
    if not root.is_dir():
        raise DocLinksError(f'root is not a directory: {root_arg}')
    output_dir = Path(output_arg)
    if not output_dir.is_absolute():
        output_dir = Path.cwd() / output_arg
    root = root.resolve()
    docs = collect_documents(root)
    sources = collect_sources(root)
    anchors = AnchorIndex()
    entries = []
    for rel in docs:
        text = read_document(root / rel)
        entries.extend(scan_document(rel, text, root, anchors))
    for rel in sources:
        text = read_document(root / rel)
        entries.extend(scan_source(rel, text, root, anchors))
    entries.sort(key=lambda e: (e['source'], e['line']))
    scanned = sorted(docs + sources, key=lambda p: p.as_posix())
    report = build_report(root_arg, scanned, entries)
    try:
        write_reports(output_dir, report)
    except OSError as exc:
        raise DocLinksError(
            f'cannot write report to {output_dir}: {exc}') from exc
    counts = report['counts']
    print('check_doc_links: scanned {documents_scanned} files, '
          '{total} links: ok={ok} broken={broken} external={external} '
          'external_local={external_local} '
          'anchor_unchecked={anchor_unchecked} '
          'unsupported={unsupported}'.format(
              documents_scanned=report['documents_scanned'], **counts))
    print(f'report: {(output_dir / JSON_NAME).as_posix()}')
    print(f'report: {(output_dir / TSV_NAME).as_posix()}')
    return 1 if counts[BROKEN] else 0


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        description='檢查 Markdown 文件與原始碼中指向不存在本機檔案或錨點的連結。')
    parser.add_argument('--root', default='.', help='掃描根目錄（預設 .）')
    parser.add_argument('--output-dir', default='target/verification/doc-links',
                        help='報表輸出資料夾')
    args = parser.parse_args(argv)
    output_dir = Path(args.output_dir)
    if not output_dir.is_absolute():
        output_dir = Path.cwd() / args.output_dir
    try:
        return run(args.root, args.output_dir)
    except DocLinksError as exc:
        remove_stale_reports(output_dir)
        print(f'check_doc_links: {exc}', file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
