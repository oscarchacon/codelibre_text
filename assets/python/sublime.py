"""CodeLibre Text's implementation of Sublime Text's ``sublime`` module.

Written from the public API reference (https://www.sublimetext.com/docs/api_reference.html).
Regions, selections, views, the window, settings, commands and timers.
What is not implemented yet is listed in ``docs/plugins.md``; most of it has a stand-in that does
nothing (folding, symbols, several windows), so plugins that use it still load.
"""

import collections
import enum
import heapq
import html
import itertools
import json
import os
import re
import sys
import threading
import time
import traceback

import codelibre_rpc
import sublime_api

# ----- constants -------------------------------------------------------------------------------

LITERAL = 1
IGNORECASE = 2
WHOLEWORD = 4
REVERSE = 8
WRAP = 16
# Deprecated popup flag, kept for old plugins.
HTML = 1

CLASS_WORD_START = 1
CLASS_WORD_END = 2
CLASS_PUNCTUATION_START = 4
CLASS_PUNCTUATION_END = 8
CLASS_SUB_WORD_START = 16
CLASS_SUB_WORD_END = 32
CLASS_LINE_START = 64
CLASS_LINE_END = 128
CLASS_EMPTY_LINE = 256

DRAW_EMPTY = 1
HIDE_ON_MINIMAP = 2
DRAW_EMPTY_AS_OVERWRITE = 4
PERSISTENT = 16
DRAW_OUTLINED = 32
DRAW_NO_FILL = 32
HIDDEN = 128
DRAW_NO_OUTLINE = 256
DRAW_SOLID_UNDERLINE = 512
DRAW_STIPPLED_UNDERLINE = 1024
DRAW_SQUIGGLY_UNDERLINE = 2048
NO_UNDO = 8192

ENCODED_POSITION = 1
TRANSIENT = 4
FORCE_GROUP = 8
SEMI_TRANSIENT = 16
ADD_TO_SELECTION = 32
REPLACE_MRU = 64
CLEAR_TO_RIGHT = 128
FORCE_CLONE = 256

MONOSPACE_FONT = 1
KEEP_OPEN_ON_FOCUS_LOST = 2
WANT_EVENT = 4

KIND_ID_AMBIGUOUS = 0
KIND_ID_KEYWORD = 1
KIND_ID_TYPE = 2
KIND_ID_FUNCTION = 3
KIND_ID_NAMESPACE = 4
KIND_ID_NAVIGATION = 5
KIND_ID_MARKUP = 6
KIND_ID_VARIABLE = 7
KIND_ID_SNIPPET = 8
KIND_ID_COLOR_REDISH = 9
KIND_ID_COLOR_ORANGISH = 10
KIND_ID_COLOR_YELLOWISH = 11
KIND_ID_COLOR_GREENISH = 12
KIND_ID_COLOR_CYANISH = 13
KIND_ID_COLOR_BLUISH = 14
KIND_ID_COLOR_PURPLISH = 15
KIND_ID_COLOR_PINKISH = 16
KIND_ID_COLOR_DARK = 17
KIND_ID_COLOR_LIGHT = 18
KIND_AMBIGUOUS = (KIND_ID_AMBIGUOUS, "", "")
KIND_KEYWORD = (KIND_ID_KEYWORD, "k", "Keyword")
KIND_TYPE = (KIND_ID_TYPE, "t", "Type")
KIND_FUNCTION = (KIND_ID_FUNCTION, "f", "Function")
KIND_NAMESPACE = (KIND_ID_NAMESPACE, "a", "Namespace")
KIND_NAVIGATION = (KIND_ID_NAVIGATION, "n", "Navigation")
KIND_MARKUP = (KIND_ID_MARKUP, "m", "Markup")
KIND_VARIABLE = (KIND_ID_VARIABLE, "v", "Variable")
KIND_SNIPPET = (KIND_ID_SNIPPET, "s", "Snippet")

DIALOG_CANCEL = 0
DIALOG_YES = 1
DIALOG_NO = 2

HOVER_TEXT = 1
HOVER_GUTTER = 2
HOVER_MARGIN = 3

COOPERATE_WITH_AUTO_COMPLETE = 2
HIDE_ON_MOUSE_MOVE = 4
HIDE_ON_MOUSE_MOVE_AWAY = 8
KEEP_ON_SELECTION_MODIFIED = 16
HIDE_ON_CHARACTER_EVENT = 32

INHIBIT_WORD_COMPLETIONS = 8
INHIBIT_EXPLICIT_COMPLETIONS = 16
DYNAMIC_COMPLETIONS = 32
INHIBIT_REORDER = 128

COMPLETION_FORMAT_TEXT = 0
COMPLETION_FORMAT_SNIPPET = 1
COMPLETION_FORMAT_COMMAND = 2
COMPLETION_FLAG_KEEP_PREFIX = 1

LAYOUT_INLINE = 0
LAYOUT_BELOW = 1
LAYOUT_BLOCK = 2

SYMBOL_SOURCE_ANY = 0
SYMBOL_SOURCE_INDEX = 1
SYMBOL_SOURCE_OPEN_FILES = 2
SYMBOL_TYPE_ANY = 0
SYMBOL_TYPE_DEFINITION = 1
SYMBOL_TYPE_REFERENCE = 2

OP_EQUAL = 0
OP_NOT_EQUAL = 1
OP_REGEX_MATCH = 2
OP_NOT_REGEX_MATCH = 3
OP_REGEX_CONTAINS = 4
OP_NOT_REGEX_CONTAINS = 5


# The same values as enums, as Sublime Text 4132 and later name them (LSP needs them).


class HoverZone(enum.IntEnum):
    TEXT = HOVER_TEXT
    GUTTER = HOVER_GUTTER
    MARGIN = HOVER_MARGIN


class NewFileFlags(enum.IntFlag):
    NONE = 0
    ENCODED_POSITION = ENCODED_POSITION
    TRANSIENT = TRANSIENT
    FORCE_GROUP = FORCE_GROUP
    SEMI_TRANSIENT = SEMI_TRANSIENT
    ADD_TO_SELECTION = ADD_TO_SELECTION
    REPLACE_MRU = REPLACE_MRU
    CLEAR_TO_RIGHT = CLEAR_TO_RIGHT
    FORCE_CLONE = FORCE_CLONE


class FindFlags(enum.IntFlag):
    NONE = 0
    LITERAL = LITERAL
    IGNORECASE = IGNORECASE
    WHOLEWORD = WHOLEWORD
    REVERSE = REVERSE
    WRAP = WRAP


class QuickPanelFlags(enum.IntFlag):
    NONE = 0
    MONOSPACE_FONT = MONOSPACE_FONT
    KEEP_OPEN_ON_FOCUS_LOST = KEEP_OPEN_ON_FOCUS_LOST
    WANT_EVENT = WANT_EVENT


class PopupFlags(enum.IntFlag):
    NONE = 0
    COOPERATE_WITH_AUTO_COMPLETE = COOPERATE_WITH_AUTO_COMPLETE
    HIDE_ON_MOUSE_MOVE = HIDE_ON_MOUSE_MOVE
    HIDE_ON_MOUSE_MOVE_AWAY = HIDE_ON_MOUSE_MOVE_AWAY
    KEEP_ON_SELECTION_MODIFIED = KEEP_ON_SELECTION_MODIFIED
    HIDE_ON_CHARACTER_EVENT = HIDE_ON_CHARACTER_EVENT


class RegionFlags(enum.IntFlag):
    NONE = 0
    DRAW_EMPTY = DRAW_EMPTY
    HIDE_ON_MINIMAP = HIDE_ON_MINIMAP
    DRAW_EMPTY_AS_OVERWRITE = DRAW_EMPTY_AS_OVERWRITE
    PERSISTENT = PERSISTENT
    DRAW_NO_FILL = DRAW_NO_FILL
    HIDDEN = HIDDEN
    DRAW_NO_OUTLINE = DRAW_NO_OUTLINE
    DRAW_SOLID_UNDERLINE = DRAW_SOLID_UNDERLINE
    DRAW_STIPPLED_UNDERLINE = DRAW_STIPPLED_UNDERLINE
    DRAW_SQUIGGLY_UNDERLINE = DRAW_SQUIGGLY_UNDERLINE
    NO_UNDO = NO_UNDO


class QueryOperator(enum.IntEnum):
    EQUAL = OP_EQUAL
    NOT_EQUAL = OP_NOT_EQUAL
    REGEX_MATCH = OP_REGEX_MATCH
    NOT_REGEX_MATCH = OP_NOT_REGEX_MATCH
    REGEX_CONTAINS = OP_REGEX_CONTAINS
    NOT_REGEX_CONTAINS = OP_NOT_REGEX_CONTAINS


class PointClassification(enum.IntFlag):
    NONE = 0
    WORD_START = CLASS_WORD_START
    WORD_END = CLASS_WORD_END
    PUNCTUATION_START = CLASS_PUNCTUATION_START
    PUNCTUATION_END = CLASS_PUNCTUATION_END
    SUB_WORD_START = CLASS_SUB_WORD_START
    SUB_WORD_END = CLASS_SUB_WORD_END
    LINE_START = CLASS_LINE_START
    LINE_END = CLASS_LINE_END
    EMPTY_LINE = CLASS_EMPTY_LINE


class AutoCompleteFlags(enum.IntFlag):
    NONE = 0
    INHIBIT_WORD_COMPLETIONS = INHIBIT_WORD_COMPLETIONS
    INHIBIT_EXPLICIT_COMPLETIONS = INHIBIT_EXPLICIT_COMPLETIONS
    DYNAMIC_COMPLETIONS = DYNAMIC_COMPLETIONS
    INHIBIT_REORDER = INHIBIT_REORDER


class CompletionItemFlags(enum.IntFlag):
    NONE = 0
    KEEP_PREFIX = COMPLETION_FLAG_KEEP_PREFIX


class DialogResult(enum.IntEnum):
    CANCEL = DIALOG_CANCEL
    YES = DIALOG_YES
    NO = DIALOG_NO


class PhantomLayout(enum.IntEnum):
    INLINE = LAYOUT_INLINE
    BELOW = LAYOUT_BELOW
    BLOCK = LAYOUT_BLOCK


class KindId(enum.IntEnum):
    AMBIGUOUS = KIND_ID_AMBIGUOUS
    KEYWORD = KIND_ID_KEYWORD
    TYPE = KIND_ID_TYPE
    FUNCTION = KIND_ID_FUNCTION
    NAMESPACE = KIND_ID_NAMESPACE
    NAVIGATION = KIND_ID_NAVIGATION
    MARKUP = KIND_ID_MARKUP
    VARIABLE = KIND_ID_VARIABLE
    SNIPPET = KIND_ID_SNIPPET
    COLOR_REDISH = KIND_ID_COLOR_REDISH
    COLOR_ORANGISH = KIND_ID_COLOR_ORANGISH
    COLOR_YELLOWISH = KIND_ID_COLOR_YELLOWISH
    COLOR_GREENISH = KIND_ID_COLOR_GREENISH
    COLOR_CYANISH = KIND_ID_COLOR_CYANISH
    COLOR_BLUISH = KIND_ID_COLOR_BLUISH
    COLOR_PURPLISH = KIND_ID_COLOR_PURPLISH
    COLOR_PINKISH = KIND_ID_COLOR_PINKISH
    COLOR_DARK = KIND_ID_COLOR_DARK
    COLOR_LIGHT = KIND_ID_COLOR_LIGHT


class UIElement(enum.IntEnum):
    """The parts of a window that can be hidden (Sublime's ``window_*_ui_element_visible``)."""

    SIDE_BAR = 1
    MINIMAP = 2
    TABS = 4
    STATUS_BAR = 8
    MENU = 16
    OPEN_FILES = 32


class FileTooLargeError(FileNotFoundError):
    """Raised when a resource exceeds file size limits (Sublime 4 raises it from ``load_resource``)."""


class SymbolSource(enum.IntEnum):
    ANY = SYMBOL_SOURCE_ANY
    INDEX = SYMBOL_SOURCE_INDEX
    OPEN_FILES = SYMBOL_SOURCE_OPEN_FILES


class SymbolType(enum.IntEnum):
    ANY = SYMBOL_TYPE_ANY
    DEFINITION = SYMBOL_TYPE_DEFINITION
    REFERENCE = SYMBOL_TYPE_REFERENCE


class CompletionFormat(enum.IntEnum):
    TEXT = COMPLETION_FORMAT_TEXT
    SNIPPET = COMPLETION_FORMAT_SNIPPET
    COMMAND = COMPLETION_FORMAT_COMMAND

# ----- application -----------------------------------------------------------------------------

# Filled by the plugin host from the editor's ``load`` request.
_paths = {"packages": "", "installed_packages": "", "cache": "", "lib": "", "executable": ""}
# Views whose selection a plugin cleared and has not refilled yet (the editor always keeps one).
_cleared_selections = set()


def version():
    """The Sublime Text build whose plugin host runs the Python we run: Package Control installs
    the libraries for that Python (compiled ones too) by it, in ``Lib/python314`` from 4203 on,
    ``Lib/python313`` from 4201 on, else ``Lib/python38``."""
    if sys.version_info >= (3, 14):
        return "4203"
    if sys.version_info >= (3, 13):
        return "4201"
    return "4200"


def channel():
    return "stable"


def platform():
    if sys.platform.startswith("win"):
        return "windows"
    if sys.platform == "darwin":
        return "osx"
    return "linux"


def arch():
    """The processor's, as Package Control names the builds of compiled libraries."""
    import platform as _platform

    machine = _platform.machine().lower()
    if machine in ("arm64", "aarch64"):
        return "arm64"
    return "x64" if sys.maxsize > 2**32 else "x32"


def executable_path():
    return _paths["executable"]


def packages_path():
    return _paths["packages"]


def installed_packages_path():
    return _paths["installed_packages"]


def cache_path():
    return _paths["cache"]


def lib_path():
    """The ``Lib`` folder (``data/Lib``): the host's modules, and the libraries Package Control
    installs for each Python."""
    return _paths["lib"]


def executable_hash():
    """What identifies this installation: version, platform and architecture, and a hash of the
    executable (of the version, when the executable cannot be read)."""
    import hashlib

    try:
        with open(executable_path(), "rb") as f:
            digest = hashlib.md5(f.read()).hexdigest()
    except OSError:
        digest = hashlib.md5(version().encode()).hexdigest()
    return (version(), "%s_%s" % (platform(), arch()), digest)


def project_history():
    """Recently opened projects: none, the editor keeps no history of them yet."""
    return []


def folder_history():
    """The folders added recently, newest first (File > Open Recent)."""
    return sublime_api.folder_history()


def choose_font_dialog(callback, default=None):
    """There is no font dialog yet: the callback hears ``None``, as when the dialog is cancelled."""
    set_timeout(lambda: callback(None), 0)


def make_sheet(sheet_id):
    """The sheet with that id (every sheet here holds a view, so it is the view's)."""
    return View(sheet_id).sheet()


def status_message(msg):
    sublime_api.status_message(str(msg))


def error_message(msg):
    sublime_api.error_message(str(msg))


def message_dialog(msg):
    sublime_api.message_dialog(str(msg))


def ok_cancel_dialog(msg, ok_title="", title=""):
    return sublime_api.ok_cancel_dialog(str(msg), str(ok_title or ""), str(title or ""))


def yes_no_cancel_dialog(msg, yes_title="", no_title="", title=""):
    return sublime_api.yes_no_cancel_dialog(str(msg), str(yes_title or ""), str(no_title or ""), str(title or ""))


def _answer_later(callback, value):
    # Sublime answers file dialogs after the call returns.
    set_timeout(lambda: callback(value))


def open_dialog(callback, file_types=[], directory=None, multi_select=False, allow_folders=False):
    # ``allow_folders`` is not supported: the native dialog picks either files or folders.
    files = sublime_api.open_dialog(directory, list(file_types))
    if files is not None and not multi_select:
        files = files[0]
    _answer_later(callback, files)


def save_dialog(callback, file_types=[], directory=None, name=None, extension=None):
    _answer_later(callback, sublime_api.save_dialog(directory, name or "", extension or "", list(file_types)))


def select_folder_dialog(callback, directory=None, multi_select=False):
    folders = sublime_api.select_folder_dialog(directory, multi_select)
    if folders is not None and not multi_select:
        folders = folders[0]
    _answer_later(callback, folders)


def find_resources(pattern):
    return sublime_api.find_resources(pattern)


def load_resource(name):
    try:
        return sublime_api.load_resource(name)
    except RuntimeError as error:
        raise FileNotFoundError(str(error)) from None


def load_binary_resource(name):
    try:
        return bytes.fromhex(sublime_api.load_binary_resource(name))
    except RuntimeError as error:
        raise FileNotFoundError(str(error)) from None


def _strip_json_comments(text):
    """Sublime's JSON without its ``//`` and ``/* */`` comments and trailing commas."""
    out = []
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c == '"':
            end = i + 1
            while end < n and text[end] != '"':
                end += 2 if text[end] == "\\" else 1
            out.append(text[i:end + 1])
            i = end + 1
        elif text.startswith("//", i):
            end = text.find("\n", i)
            i = n if end < 0 else end
        elif text.startswith("/*", i):
            end = text.find("*/", i + 2)
            i = n if end < 0 else end + 2
        else:
            if c in "]}":
                # Drop a trailing comma (strings are whole items of ``out``, so never touched).
                j = len(out) - 1
                while j >= 0 and out[j].isspace():
                    j -= 1
                if j >= 0 and out[j] == ",":
                    del out[j]
            out.append(c)
            i += 1
    return "".join(out)


def expand_variables(value, variables):
    """``$name``, ``${name}``, ``${name:default}`` and ``${name/regex/replacement/}`` in a string,
    or in every string of a list or dict."""
    if isinstance(value, str):
        return sublime_api.expand_variables(value, variables)
    if isinstance(value, list):
        return [expand_variables(item, variables) for item in value]
    if isinstance(value, dict):
        return {key: expand_variables(item, variables) for key, item in value.items()}
    return value


def decode_value(data):
    """Parses Sublime's JSON (comments and trailing commas allowed), as in resource files."""
    return json.loads(_strip_json_comments(data))


def encode_value(value, pretty=False):
    return json.dumps(value, indent=4 if pretty else None)


def get_clipboard(size_limit=16777216):
    return sublime_api.get_clipboard()[:size_limit]


def set_clipboard(text):
    sublime_api.set_clipboard(str(text))


class _Timers:
    """Callbacks waiting for their time. The main thread's ones (``set_timeout``) are run by the
    host's main loop (``run_due``); the async ones run on their own thread, like Sublime's."""

    def __init__(self, own_thread):
        self._condition = threading.Condition()
        self._heap = []
        self._count = itertools.count()
        self._own_thread = own_thread
        self._thread = None

    def add(self, callback, delay):
        with self._condition:
            due = time.monotonic() + max(delay or 0, 0) / 1000.0
            heapq.heappush(self._heap, (due, next(self._count), callback))
            if self._own_thread and self._thread is None:
                self._thread = threading.Thread(target=self._run_forever, name="sublime async", daemon=True)
                self._thread.start()
            self._condition.notify_all()

    def clear(self):
        with self._condition:
            del self._heap[:]

    def next_delay(self):
        """Seconds until the next callback is due, or None when there is none."""
        with self._condition:
            return max(0.0, self._heap[0][0] - time.monotonic()) if self._heap else None

    def run_due(self):
        """Runs the callbacks that are due (not the ones they add, which wait for the next turn)."""
        with self._condition:
            now, limit = time.monotonic(), next(self._count)
        while True:
            with self._condition:
                if not self._heap or self._heap[0][0] > now or self._heap[0][1] > limit:
                    return
                callback = heapq.heappop(self._heap)[2]
            _run_callback(callback)

    def _run_forever(self):
        while True:
            with self._condition:
                while True:
                    wait = self._heap[0][0] - time.monotonic() if self._heap else None
                    if wait is not None and wait <= 0:
                        callback = heapq.heappop(self._heap)[2]
                        break
                    self._condition.wait(wait)
            _run_callback(callback)


def _run_callback(callback):
    try:
        callback()
    except Exception:
        traceback.print_exc()


_main_timers = _Timers(own_thread=False)
_async_timers = _Timers(own_thread=True)


def set_timeout(callback, delay=0):
    _main_timers.add(callback, delay)
    if threading.current_thread() is not threading.main_thread():
        # The main thread may be waiting for a request: wake it so it sees the new timer.
        codelibre_rpc.post({"op": "wake"})


def set_timeout_async(callback, delay=0):
    _async_timers.add(callback, delay)


# Callbacks of open panels, by id: {"select": f, "highlight": f, ..., "final": names that close it}.
_callbacks = {}
_callback_ids = itertools.count(1)


def _input_panel_info(info):
    """What the editor needs of an input handler's panel: its breadcrumb, and whether Backspace in
    an empty field goes back (the ``back`` callback)."""
    if not info:
        return None
    return {"breadcrumb": [str(crumb) for crumb in info.get("breadcrumb", [])], "back": info.get("on_back") is not None}


def _register_callbacks(final, **functions):
    callback_id = next(_callback_ids)
    _callbacks[callback_id] = dict(functions, final=final)
    return callback_id


def run_callback(callback_id, name, args):
    """The editor answers a panel: ``select`` / ``highlight`` (quick panel), ``done`` / ``change``
    / ``cancel`` (input panel). A final answer forgets the panel."""
    entry = _callbacks.get(callback_id)
    if entry is None:
        return
    if name in entry["final"]:
        del _callbacks[callback_id]
    function = entry.get(name)
    if function is not None:
        function(*args)


class QuickPanelItem:
    def __init__(self, trigger, details="", annotation="", kind=KIND_AMBIGUOUS):
        self.trigger = trigger
        self.details = details
        self.annotation = annotation
        self.kind = kind

    def __repr__(self):
        return "QuickPanelItem(%r, %r, %r, %r)" % (self.trigger, self.details, self.annotation, self.kind)


HistoricPosition = collections.namedtuple("HistoricPosition", ["pt", "row", "col", "col_utf16", "col_utf8"])
TextChange = collections.namedtuple("TextChange", ["a", "b", "len_utf16", "len_utf8", "str"])


class ListInputItem:
    """A row of a ``ListInputHandler``: what it shows and the value the command gets."""

    def __init__(self, text, value, details="", annotation="", kind=KIND_AMBIGUOUS):
        self.text = text
        self.value = value
        self.details = details
        self.annotation = annotation
        self.kind = kind

    def __repr__(self):
        return "ListInputItem(%r, %r, %r, %r, %r)" % (self.text, self.value, self.details, self.annotation, self.kind)


def _html_text(text):
    """The text of Sublime's minihtml (what QuickPanelItem details and annotations hold): tags
    dropped, ``<br>`` as a space, entities decoded, runs of spaces as one."""
    text = re.sub(r"<br\s*/?>", " ", str(text), flags=re.IGNORECASE)
    text = html.unescape(re.sub(r"<[^>]*>", "", text))
    return " ".join(text.split())


def _quick_panel_item(item):
    """A quick panel row as ``[caption, detail lines, hint, kind letter, details are minihtml]``:
    from a string, a list of strings (the caption, then detail lines of plain text), a
    QuickPanelItem or a ListInputItem (their details are minihtml, which the editor reads)."""
    if isinstance(item, ListInputItem):
        item = QuickPanelItem(item.text, item.details, item.annotation, item.kind)
    if isinstance(item, QuickPanelItem):
        details = item.details if isinstance(item.details, (list, tuple)) else [item.details]
        letter = item.kind[1] if isinstance(item.kind, (list, tuple)) and len(item.kind) > 1 else ""
        return [str(item.trigger), [str(d) for d in details if d], _html_text(item.annotation or ""), letter, True]
    if isinstance(item, (list, tuple)):
        return [str(item[0]) if item else "", [str(d) for d in item[1:] if d], "", "", False]
    return [str(item), [], "", "", False]


def active_window():
    return Window(sublime_api.active_window())


def windows():
    return [Window(window_id) for window_id in sublime_api.windows()]


def run_command(cmd, args=None):
    sublime_api.run_command("application", 0, cmd, args)


def load_settings(base_name):
    return Settings(["file", base_name])


def save_settings(base_name):
    sublime_api.save_settings(base_name)


def log_commands(flag=None):
    pass


def log_input(flag=None):
    pass


def log_result_regex(flag=None):
    pass


def log_indexing(flag=None):
    pass


def log_build_systems(flag=None):
    pass


def log_control_tree(flag=None):
    pass


def log_fps(flag=None):
    pass


def get_log_commands():
    return False


def get_log_input():
    return False


def get_log_result_regex():
    return False


def get_log_indexing():
    return False


def get_log_build_systems():
    return False


def get_log_control_tree():
    return False


def get_log_fps():
    return False


def get_clipboard_async(callback, size_limit=16777216):
    text = get_clipboard(size_limit)
    set_timeout(lambda: callback(text))


def get_macro():
    return []


def ui_info():
    preferences = load_settings("Preferences.sublime-settings")
    info = sublime_api.ui_info()
    info.setdefault("theme", {})["resolved_value"] = preferences.get("theme", "")
    info.setdefault("color_scheme", {})["resolved_value"] = preferences.get("color_scheme", "")
    return info


def command_url(cmd, args=None):
    return "subl:%s %s" % (cmd, json.dumps(args)) if args else "subl:%s" % cmd


def html_format_command(cmd, args=None):
    return cmd


def format_command(cmd, args=None):
    return "%s %s" % (cmd, json.dumps(args)) if args else cmd


# Syntax definitions are syntect's (``syntax_engine.rs``): those of the packages (their ``path`` is
# the resource) and syntect's own (whose ``path`` is their name).
def list_syntaxes():
    return [Syntax(path, name, hidden, scope) for path, name, hidden, scope, _ in sublime_api.list_syntaxes()]


def syntax_from_path(path):
    for syntax in list_syntaxes():
        if syntax.path == path:
            return syntax
    return None


def find_syntax_by_name(name):
    return [syntax for syntax in list_syntaxes() if syntax.name == name]


def find_syntax_by_scope(scope):
    return [syntax for syntax in list_syntaxes() if syntax.scope == scope]


def find_syntax_for_file(path, first_line=""):
    """The syntax the editor would give a file of that name (and first line)."""
    name = sublime_api.find_syntax_for_file(str(path), first_line or "")
    found = find_syntax_by_name(name)
    return found[0] if found else None


def score_selector(scope_name, selector):
    """How well ``selector`` matches ``scope_name`` (space-separated scopes, outermost first): 0 when
    it does not (``entities::selector`` in the editor)."""
    return sublime_api.score_selector(scope_name, selector)


# ----- regions and selections --------------------------------------------------------------------

class Region:
    """A range of the buffer: ``a`` is where it starts (the anchor), ``b`` where the caret is."""

    __slots__ = ("a", "b", "xpos")

    def __init__(self, a, b=None, xpos=-1):
        if b is None:
            b = a
        self.a = a
        self.b = b
        self.xpos = xpos

    def __str__(self):
        return "(%d, %d)" % (self.a, self.b)

    def __repr__(self):
        return "Region(%d, %d)" % (self.a, self.b)

    def __len__(self):
        return self.size()

    def __eq__(self, rhs):
        return isinstance(rhs, Region) and self.a == rhs.a and self.b == rhs.b

    def __hash__(self):
        return hash((self.a, self.b))

    def __lt__(self, rhs):
        return (self.begin(), self.end()) < (rhs.begin(), rhs.end())

    def __iter__(self):
        return iter((self.a, self.b))

    def __contains__(self, value):
        return self.contains(value)

    def to_tuple(self):
        return (self.a, self.b)

    def empty(self):
        return self.a == self.b

    def begin(self):
        return min(self.a, self.b)

    def end(self):
        return max(self.a, self.b)

    def size(self):
        return abs(self.a - self.b)

    def contains(self, x):
        if isinstance(x, Region):
            return self.begin() <= x.begin() and x.end() <= self.end()
        return self.begin() <= x <= self.end()

    def cover(self, rhs):
        if self.a > self.b:
            return Region(max(self.a, rhs.end()), min(self.b, rhs.begin()))
        return Region(min(self.a, rhs.begin()), max(self.b, rhs.end()))

    def intersection(self, rhs):
        if self.end() <= rhs.begin() or rhs.end() <= self.begin():
            return Region(0)
        return Region(max(self.begin(), rhs.begin()), min(self.end(), rhs.end()))

    def intersects(self, rhs):
        if self.empty() or rhs.empty():
            return self.begin() == rhs.begin()
        return self.begin() < rhs.end() and rhs.begin() < self.end()


def _region(value):
    return Region(value) if isinstance(value, int) else value


def _merge(regions):
    """Sorted regions with overlapping ones (and repeated carets) merged, as Sublime keeps them."""
    merged = []
    for region in sorted(regions):
        last = merged[-1] if merged else None
        if last is None:
            merged.append(region)
            continue
        touches_caret = region.begin() == last.end() and (region.empty() or last.empty())
        if region.begin() < last.end() or region == last or touches_caret:
            merged[-1] = last.cover(region)
        else:
            merged.append(region)
    return merged


class Selection:
    """``view.sel()``: the view's selections, sorted by position."""

    def __init__(self, view_id):
        self.view_id = view_id

    def _get(self):
        if self.view_id in _cleared_selections:
            return []
        return [Region(a, b) for a, b in sublime_api.view_selection_get(self.view_id)]

    def _set(self, regions):
        if not regions:
            _cleared_selections.add(self.view_id)
            return
        _cleared_selections.discard(self.view_id)
        sublime_api.view_selection_set(self.view_id, [[r.a, r.b] for r in _merge(regions)])

    def __len__(self):
        return len(self._get())

    def __getitem__(self, index):
        return self._get()[index]

    def __iter__(self):
        return iter(self._get())

    def __eq__(self, rhs):
        return isinstance(rhs, Selection) and list(self) == list(rhs)

    def __str__(self):
        return "[%s]" % ", ".join(str(r) for r in self._get())

    def __repr__(self):
        return "Selection(%s)" % ", ".join(repr(r) for r in self._get())

    def is_valid(self):
        return View(self.view_id).is_valid()

    def clear(self):
        self._set([])

    def add(self, x):
        self._set(self._get() + [_region(x)])

    def add_all(self, regions):
        self._set(self._get() + [_region(x) for x in regions])

    def subtract(self, region):
        kept = []
        for r in self._get():
            if not r.intersects(region):
                kept.append(r)
                continue
            if r.begin() < region.begin():
                kept.append(Region(r.begin(), region.begin()))
            if region.end() < r.end():
                kept.append(Region(region.end(), r.end()))
        self._set(kept)

    def contains(self, region):
        return any(r.contains(region) for r in self._get())

    def has_empty_region(self):
        return any(r.empty() for r in self._get())

    def has_non_empty_region(self):
        return any(not r.empty() for r in self._get())

    def has_multiple_non_empty_regions(self):
        return sum(1 for r in self._get() if not r.empty()) > 1


# ----- settings ----------------------------------------------------------------------------------

# ``add_on_change`` callbacks by settings object (the same file seen through any Settings) and tag.
_on_change = {}


def _settings_changed(target):
    """Calls the ``add_on_change`` callbacks of a settings object that changed."""
    for callback in list(_on_change.get(tuple(target), {}).values()):
        try:
            callback()
        except Exception:
            traceback.print_exc()


class Settings:
    """A view's settings, a settings file (``load_settings``) or the window's settings."""

    def __init__(self, target):
        self.target = target

    @property
    def settings_id(self):
        """Never 0, which in Sublime means an invalid object."""
        return (hash(tuple(self.target)) & 0x7fffffff) or 1

    def __getitem__(self, key):
        found, value = sublime_api.settings_get(self.target, key)
        if not found:
            raise KeyError(key)
        return value

    def __setitem__(self, key, value):
        self.set(key, value)

    def __delitem__(self, key):
        self.erase(key)

    def __contains__(self, key):
        return self.has(key)

    def get(self, key, default=None):
        found, value = sublime_api.settings_get(self.target, key)
        return value if found and value is not None else default

    def has(self, key):
        return sublime_api.settings_get(self.target, key)[0]

    def set(self, key, value):
        sublime_api.settings_set(self.target, key, value)
        _settings_changed(self.target)

    def erase(self, key):
        sublime_api.settings_erase(self.target, key)
        _settings_changed(self.target)

    def setdefault(self, key, value):
        if not self.has(key):
            self.set(key, value)
        return self.get(key)

    def update(self, other=(), **kwargs):
        pairs = other.items() if hasattr(other, "items") else other
        for key, value in list(pairs) + list(kwargs.items()):
            self.set(key, value)

    def to_dict(self):
        return sublime_api.settings_all(self.target)

    def add_on_change(self, tag, callback):
        # A plugin's own changes call it at once; the editor reports its own (``settings_changed``).
        _on_change.setdefault(tuple(self.target), {})[tag] = callback
        sublime_api.settings_watch(self.target)

    def clear_on_change(self, tag):
        _on_change.get(tuple(self.target), {}).pop(tag, None)


# ----- views and windows -------------------------------------------------------------------------

Syntax = collections.namedtuple("Syntax", ["path", "name", "hidden", "scope"])


class Buffer:
    """The text of a file, shown by one view or more (its clones)."""

    def __init__(self, buffer_id):
        self.buffer_id = buffer_id

    def __eq__(self, rhs):
        return isinstance(rhs, Buffer) and self.buffer_id == rhs.buffer_id

    def __hash__(self):
        return self.buffer_id

    def __repr__(self):
        return "Buffer(%d)" % self.buffer_id

    def id(self):
        return self.buffer_id

    def file_name(self):
        view = self.primary_view()
        return view.file_name() if view is not None else None

    def views(self):
        return [View(view_id) for view_id in sublime_api.buffer_views(self.buffer_id)]

    def primary_view(self):
        view_id = sublime_api.buffer_primary_view(self.buffer_id)
        return View(view_id) if view_id else None


class ContextStackFrame:
    """A context of a syntax at a point (``view.context_backtrace``)."""

    __slots__ = ("context_name", "source_file", "source_location")

    def __init__(self, context_name, source_file, source_location):
        self.context_name = context_name
        self.source_file = source_file
        self.source_location = source_location

    def __repr__(self):
        return "ContextStackFrame(%r, %r, %r)" % (self.context_name, self.source_file, self.source_location)

    def __eq__(self, other):
        return isinstance(other, ContextStackFrame) and (self.context_name, self.source_file) == (
            other.context_name, other.source_file)


class SymbolRegion:
    """A symbol of a view: its name, region, syntax, ``SYMBOL_TYPE_*`` and kind."""

    __slots__ = ("name", "region", "syntax", "type", "kind")

    def __init__(self, name, region, syntax, type, kind):
        self.name = name
        self.region = region
        self.syntax = syntax
        self.type = type
        self.kind = kind

    def __repr__(self):
        return "SymbolRegion(%r, %r, %r, %r, %r)" % (self.name, self.region, self.syntax, self.type, self.kind)


class SymbolLocation:
    """Where a symbol is (``window.symbol_locations``): its file, line and column, syntax and kind."""

    __slots__ = ("path", "display_name", "row", "col", "syntax", "type", "kind")

    def __init__(self, path, display_name, row, col, syntax, type, kind):
        self.path = path
        self.display_name = display_name
        self.row = row
        self.col = col
        self.syntax = syntax
        self.type = type
        self.kind = kind

    def __repr__(self):
        return "SymbolLocation(%r, %r, %r, %r)" % (self.path, self.row, self.col, self.syntax)

    def path_encoded_position(self):
        """``path:row:col``, as ``open_file`` with ``ENCODED_POSITION`` reads it."""
        return "%s:%s:%s" % (self.path, self.row, self.col)


class View:
    """A tab showing a document. ``view_id`` is the editor's document id."""

    def __init__(self, view_id):
        self.view_id = view_id
        self.selection = Selection(view_id)

    def __eq__(self, rhs):
        return isinstance(rhs, View) and self.view_id == rhs.view_id

    def __hash__(self):
        return self.view_id

    def __bool__(self):
        return self.view_id != 0

    def __repr__(self):
        return "View(%d)" % self.view_id

    def __len__(self):
        return self.size()

    def id(self):
        return self.view_id

    def buffer_id(self):
        """The buffer it shows: the same for every view of a file (``clone_file``)."""
        return sublime_api.view_buffer_id(self.view_id)

    def buffer(self):
        return Buffer(self.buffer_id())

    def primary_view(self):
        return self.buffer().primary_view() or self

    def is_valid(self):
        return sublime_api.view_is_valid(self.view_id)

    def is_primary(self):
        """The view the buffer was opened in (not a clone)."""
        return sublime_api.view_is_primary(self.view_id)

    def window(self):
        window_id = sublime_api.view_window(self.view_id)
        return Window(window_id) if window_id else None

    def clones(self):
        """The other views of its buffer."""
        return [View(view_id) for view_id in sublime_api.view_clones(self.view_id)]

    def file_name(self):
        return sublime_api.view_file_name(self.view_id)

    def name(self):
        return sublime_api.view_name(self.view_id)

    def set_name(self, name):
        sublime_api.view_set_name(self.view_id, name)

    def retarget(self, new_fname):
        """The file the buffer saves to from now on (its text is kept)."""
        sublime_api.view_retarget(self.view_id, str(new_fname))

    def set_reference_document(self, reference):
        """The text the incremental diff compares with: there is no diff in the gutter yet."""

    def reset_reference_document(self):
        """See ``set_reference_document``."""

    def begin_edit(self, edit_token, cmd, args=None):
        """Sublime's own plugin host opens an edit with it; here edits need no opening."""
        return Edit(edit_token)

    def end_edit(self, edit):
        edit.edit_token = 0

    def indentation_level(self, pt):
        """The indentation of ``pt``'s line in units of ``tab_size``, a part counting as a whole:
        ``"  b"`` with 4 is 1, ``"\\t  z"`` is 2 (as Sublime 4215 answers)."""
        line = self.substr(self.line(pt))
        return self._indent_units(line)

    def _indent_units(self, line):
        tab_size = int(self.settings().get("tab_size", 4) or 4)
        columns = 0
        for c in line:
            if c == " ":
                columns += 1
            elif c == "\t":
                columns += tab_size - columns % tab_size
            else:
                break
        return -(-columns // tab_size)

    def indented_region(self, pt):
        """The block of lines around ``pt``'s indented as much or more, as Sublime 4215 answers:
        a blank line (or one of only spaces) takes the level of the next line that is not; level
        0 is an empty region at the line's start; blank lines inside the block and before it
        count, those after it do not. It ends after the last line's newline."""
        text = self.substr(Region(0, self.size()))
        pt = max(0, min(int(pt), len(text)))
        # Each line's start and its end after the newline (the last line may have none).
        starts, at = [], 0
        for line in text.split("\n"):
            starts.append(at)
            at += len(line) + 1
        ends = [min(start + len(line) + 1, len(text)) for start, line in zip(starts, text.split("\n"))]
        lines = text.split("\n")
        row = text.count("\n", 0, pt)
        blank = [not line.strip() for line in lines]
        units = [self._indent_units(line) for line in lines]

        def level(i):
            for j in range(i, len(lines)):
                if not blank[j]:
                    return units[j]
            return 0

        wanted = level(row)
        if wanted == 0:
            return Region(starts[row], starts[row])
        first = row
        while first > 0 and (blank[first - 1] or units[first - 1] >= wanted):
            first -= 1
        last = row
        for j in range(row + 1, len(lines)):
            if blank[j]:
                continue
            if units[j] < wanted:
                break
            last = j
        return Region(starts[first], ends[last])

    def utf8_code_units(self, tp=None):
        """The UTF-8 bytes before ``tp`` (or in the whole text)."""
        end = self.size() if tp is None else tp
        return len(self.substr(Region(0, end)).encode("utf-8"))

    def utf16_code_units(self, tp=None):
        """The UTF-16 units before ``tp`` (or in the whole text): 2 for a char above U+FFFF."""
        end = self.size() if tp is None else tp
        return len(self.substr(Region(0, end)).encode("utf-16-le")) // 2

    def is_loading(self):
        return False

    def is_dirty(self):
        return sublime_api.view_is_dirty(self.view_id)

    def change_count(self):
        return sublime_api.view_change_count(self.view_id)

    def is_read_only(self):
        return sublime_api.view_is_read_only(self.view_id)

    def set_read_only(self, read_only):
        sublime_api.view_set_read_only(self.view_id, bool(read_only))

    def is_scratch(self):
        return sublime_api.view_is_scratch(self.view_id)

    def set_scratch(self, scratch):
        sublime_api.view_set_scratch(self.view_id, bool(scratch))

    def close(self, on_close=None):
        closed = sublime_api.view_close(self.view_id)
        if on_close is not None:
            set_timeout(lambda: on_close(closed))
        return closed

    def encoding(self):
        return sublime_api.view_encoding(self.view_id)

    def line_endings(self):
        return sublime_api.view_line_endings(self.view_id)

    def set_line_endings(self, line_endings):
        sublime_api.view_set_line_endings(self.view_id, line_endings)

    def syntax(self):
        name = sublime_api.view_syntax(self.view_id)
        found = find_syntax_by_name(name)
        return found[0] if found else Syntax(name, name, False, "")

    def assign_syntax(self, syntax):
        if isinstance(syntax, Syntax):
            syntax = syntax.path or syntax.name
        sublime_api.view_assign_syntax(self.view_id, syntax)

    def set_syntax_file(self, syntax_file):
        self.assign_syntax(syntax_file)

    def settings(self):
        return Settings(["view", self.view_id])

    def size(self):
        return sublime_api.view_size(self.view_id)

    def substr(self, x):
        if isinstance(x, Region):
            return sublime_api.view_cached_substr(self.view_id, x.begin(), x.end())
        return sublime_api.view_cached_substr(self.view_id, x, x + 1)

    def insert(self, edit, pt, text):
        return sublime_api.view_insert(self.view_id, pt, text)

    def erase(self, edit, region):
        sublime_api.view_erase(self.view_id, region.begin(), region.end())

    def replace(self, edit, region, text):
        sublime_api.view_replace(self.view_id, region.begin(), region.end(), text)

    def sel(self):
        return self.selection

    def line(self, x):
        r = _region(x)
        return Region(*sublime_api.view_line(self.view_id, r.begin(), r.end()))

    def full_line(self, x):
        r = _region(x)
        return Region(*sublime_api.view_full_line(self.view_id, r.begin(), r.end()))

    def lines(self, region):
        return [Region(a, b) for a, b in sublime_api.view_lines(self.view_id, region.begin(), region.end())]

    def split_by_newlines(self, region):
        pieces = []
        start = region.begin()
        for line in self.substr(region).split("\n"):
            pieces.append(Region(start, start + len(line)))
            start += len(line) + 1
        return pieces

    def word(self, x):
        r = _region(x)
        return Region(*sublime_api.view_word(self.view_id, r.begin(), r.end()))

    def rowcol(self, tp):
        row, col = sublime_api.view_rowcol(self.view_id, tp)
        return (row, col)

    def text_point(self, row, col):
        return sublime_api.view_text_point(self.view_id, row, col)

    def find(self, pattern, start_pt, flags=0):
        return Region(*sublime_api.view_find(self.view_id, pattern, start_pt, flags))

    def find_all(self, pattern, flags=0, fmt=None, extractions=None):
        regions = [Region(a, b) for a, b in sublime_api.view_find_all(self.view_id, pattern, flags)]
        if fmt is not None and extractions is not None:
            expression = re.compile(re.escape(pattern) if flags & LITERAL else pattern,
                                    re.IGNORECASE if flags & IGNORECASE else 0)
            for region in regions:
                match = expression.match(self.substr(region))
                extractions.append(match.expand(fmt) if match else "")
        return regions

    def run_command(self, cmd, args=None):
        sublime_api.run_command("view", self.view_id, cmd, args)

    def show(self, x, show_surrounds=True, keep_to_left=False, animate=True):
        point = _point_of(x)
        if point is not None:
            sublime_api.view_show(self.view_id, point, False)

    def show_at_center(self, x, animate=True):
        point = _point_of(x)
        if point is not None:
            sublime_api.view_show(self.view_id, point, True)

    def visible_region(self):
        return Region(*sublime_api.view_visible_region(self.view_id))

    def find_all_results(self):
        """The results of the view's ``result_*`` settings: ``(file, line, column)`` tuples."""
        return [(file, row, col) for file, row, col, _ in sublime_api.view_find_all_results(self.view_id)]

    def find_all_results_with_text(self):
        return [tuple(result) for result in sublime_api.view_find_all_results(self.view_id)]

    # Scopes come from the syntax engine (syntect), one line parsed again per question.
    def scope_name(self, pt):
        return sublime_api.view_scope_name(self.view_id, pt)

    def match_selector(self, pt, selector):
        return self.score_selector(pt, selector) > 0

    def score_selector(self, pt, selector):
        return score_selector(self.scope_name(pt), selector)

    def extract_scope(self, pt):
        return Region(*sublime_api.view_extract_scope(self.view_id, pt))

    def expand_to_scope(self, pt, selector):
        """The run of text around ``pt`` that ``selector`` matches, or None."""
        for a, b in sublime_api.view_find_by_selector(self.view_id, selector):
            if a <= pt <= b:
                return Region(a, b)
        return None

    def find_by_selector(self, selector):
        return [Region(a, b) for a, b in sublime_api.view_find_by_selector(self.view_id, selector)]

    def extract_tokens_with_scopes(self, region):
        return [(Region(a, b), scope) for (a, b), scope in
                sublime_api.view_extract_tokens_with_scopes(self.view_id, region.begin(), region.end())]

    def context_backtrace(self, pt):
        """The syntax's contexts at ``pt``, outermost first, as ``ContextStackFrame``s (their
        ``source_location`` is not known: ``(-1, -1)``)."""
        return [ContextStackFrame(name, source, (-1, -1))
                for name, source in sublime_api.view_context_backtrace(self.view_id, int(pt))]

    def meta_info(self, key, pt):
        """The ``.tmPreferences`` setting ``key`` that applies at ``pt`` (``shellVariables``…)."""
        return sublime_api.view_meta_info(self.view_id, str(key), int(pt))

    def style(self):
        """The color scheme's global colors (``foreground``, ``background``, ``caret``…), each
        ``#rrggbb`` or ``#rrggbbaa``."""
        return sublime_api.view_style(self.view_id)

    def style_for_scope(self, scope):
        """What the color scheme gives ``scope`` (scopes separated by spaces): ``foreground``,
        ``background`` when a rule sets one, ``bold`` / ``italic`` / ``underline`` when set. The
        ``source_*`` keys (which rule it was) are always empty."""
        return sublime_api.view_style_for_scope(self.view_id, scope)

    # Symbols: the ``showInSymbolList`` (and indexed) selectors of the packages' ``.tmPreferences``,
    # with their ``symbolTransformation``; without them, ``entity.name`` scopes.
    def _symbol_regions(self, which, type):
        return [SymbolRegion(name, Region(a, b), syntax, type, tuple(kind))
                for name, (a, b), syntax, kind in sublime_api.view_symbol_regions(self.view_id, which)]

    def symbol_regions(self):
        return self._symbol_regions("symbols", SYMBOL_TYPE_DEFINITION)

    def indexed_symbol_regions(self, type=SYMBOL_TYPE_ANY):
        found = []
        if type in (SYMBOL_TYPE_ANY, SYMBOL_TYPE_DEFINITION):
            found += self._symbol_regions("indexed", SYMBOL_TYPE_DEFINITION)
        if type in (SYMBOL_TYPE_ANY, SYMBOL_TYPE_REFERENCE):
            found += self._symbol_regions("references", SYMBOL_TYPE_REFERENCE)
        return sorted(found, key=lambda s: s.region.begin())

    def symbols(self):
        return [(s.region, s.name) for s in self.symbol_regions()]

    def indexed_symbols(self):
        return [(s.region, s.name) for s in self.indexed_symbol_regions(SYMBOL_TYPE_DEFINITION)]

    def indexed_references(self):
        return [(s.region, s.name) for s in self.indexed_symbol_regions(SYMBOL_TYPE_REFERENCE)]

    def get_symbols(self):
        return self.symbols()

    def classify(self, pt):
        """Sublime's ``CLASS_*`` flags of the point: word and punctuation starts and ends, line
        starts and ends, empty lines, sub-word starts and ends."""
        return sublime_api.view_classify(self.view_id, int(pt))

    def find_by_class(self, pt, forward, classes, separators="", sub_word_separators=""):
        """The next point (or previous, ``forward=False``) whose ``classify`` has one of
        ``classes``; the end (or start) of the text when none has."""
        return sublime_api.view_find_by_class(self.view_id, int(pt), bool(forward), int(classes), separators or "",
                                              sub_word_separators or "")

    def expand_by_class(self, x, classes, separators="", sub_word_separators=""):
        """``x`` grown on both sides to the nearest points with one of ``classes``."""
        r = _region(x)
        a = sublime_api.view_find_by_class(self.view_id, r.begin(), False, int(classes), separators or "",
                                           sub_word_separators or "")
        b = sublime_api.view_find_by_class(self.view_id, r.end(), True, int(classes), separators or "",
                                           sub_word_separators or "")
        return Region(a, b)

    def show_popup(self, content, flags=0, location=-1, max_width=320, max_height=240, on_navigate=None,
                   on_hide=None):
        """Shows minihtml ``content`` in a popup at ``location`` (the caret when -1), replacing
        any popup. ``on_navigate(href)`` hears its links, ``on_hide()`` when it goes."""
        callback = None
        if on_navigate is not None or on_hide is not None:
            callback = _register_callbacks(("hide",), navigate=on_navigate, hide=on_hide)
        sublime_api.view_show_popup(self.view_id, content, int(flags), int(location), max_width, max_height, callback)

    def update_popup(self, content):
        sublime_api.view_update_popup(self.view_id, content)

    def is_popup_visible(self):
        return sublime_api.view_is_popup_visible(self.view_id)

    def hide_popup(self):
        sublime_api.view_hide_popup(self.view_id)

    def show_popup_menu(self, items, on_select, flags=0):
        """A menu of ``items`` (strings) at the mouse; ``on_select(index)``, -1 when dismissed."""
        callback = _register_callbacks(("select",), select=on_select) if on_select is not None else None
        sublime_api.view_show_popup_menu(self.view_id, [str(item) for item in items], callback)

    def add_phantom(self, key, region, content, layout, on_navigate=None):
        """Shows minihtml ``content`` at ``region`` (drawn after the end of its line); its id."""
        callback = _register_callbacks((), navigate=on_navigate) if on_navigate is not None else None
        pid = sublime_api.view_add_phantom(self.view_id, key, region.a, region.b, content, int(layout), callback)
        _phantoms.setdefault((self.view_id, key), set()).add(pid)
        if callback is not None:
            _phantom_callbacks[pid] = callback
        return pid

    def erase_phantoms(self, key):
        sublime_api.view_erase_phantoms(self.view_id, key)
        for pid in _phantoms.pop((self.view_id, key), ()):
            _callbacks.pop(_phantom_callbacks.pop(pid, None), None)

    def erase_phantom_by_id(self, pid):
        sublime_api.view_erase_phantom_by_id(self.view_id, pid)
        _callbacks.pop(_phantom_callbacks.pop(pid, None), None)
        for pids in _phantoms.values():
            pids.discard(pid)

    def query_phantom(self, pid):
        """``[Region]`` where the phantom is now (edits move it), or ``[]`` if it is gone."""
        return [Region(a, b) for a, b in sublime_api.view_query_phantom(self.view_id, pid)]

    def query_phantoms(self, pids):
        return [Region(a, b) for a, b in sublime_api.view_query_phantoms(self.view_id, list(pids))]

    def is_auto_complete_visible(self):
        return sublime_api.view_is_auto_complete_visible(self.view_id)

    def preserve_auto_complete_on_focus_lost(self):
        pass

    def extract_completions(self, prefix, tp=-1):
        """The words of the view that start with ``prefix``, nearest to ``tp`` (the caret) first."""
        return sublime_api.view_extract_completions(self.view_id, prefix, int(tp))

    @staticmethod
    def _region_list(x):
        regions = [x] if isinstance(x, Region) else list(x)
        return [[r.a, r.b] for r in regions]

    def fold(self, x):
        """Folds a region or a list of them; False when all of it was folded already."""
        return sublime_api.view_fold(self.view_id, self._region_list(x))

    def unfold(self, x):
        """Unfolds the folds that touch a region or a list of them; the regions unfolded."""
        return [Region(a, b) for a, b in sublime_api.view_unfold(self.view_id, self._region_list(x))]

    def folded_regions(self):
        return [Region(a, b) for a, b in sublime_api.view_folded_regions(self.view_id)]

    def is_folded(self, region):
        """Whether all of ``region`` is inside a fold."""
        return any(f.contains(region) for f in self.folded_regions())

    def overwrite_status(self):
        return sublime_api.view_overwrite_status(self.view_id)

    def set_overwrite_status(self, value):
        sublime_api.view_set_overwrite_status(self.view_id, bool(value))

    def command_history(self, index, modifying_only=False):
        return ("", None, 0)

    def clear_undo_stack(self):
        pass

    def has_non_empty_selection_region(self):
        return any(not r.empty() for r in self.sel())

    def is_in_edit(self):
        return False

    def element(self):
        return None

    def sheet(self):
        return _make_sheet(self.view_id)

    def sheet_id(self):
        return self.view_id

    def set_encoding(self, encoding_name):
        sublime_api.view_set_encoding(self.view_id, encoding_name)

    def export_to_html(self, regions=None, minihtml=False, enclosing_tags=False, font_size=True,
                       font_family=True):
        """The text as HTML with the color scheme's styles: the regions given (a region or a
        list), or the whole view. ``enclosing_tags`` wraps it in a ``<div>`` with the background
        color, the font size and the font family."""
        if regions is None:
            sent = None
        else:
            if isinstance(regions, Region):
                regions = [regions]
            sent = [[region.a, region.b] for region in regions]
        return sublime_api.view_export_to_html(
            self.view_id, sent, bool(minihtml), bool(enclosing_tags), bool(font_size), bool(font_family))

    def transform_region_from(self, region, change_id):
        return region

    def change_id(self):
        return (self.change_count(), 0, 0)

    def rowcol_utf8(self, tp):
        row, col = self.rowcol(tp)
        line = self.substr(Region(self.text_point(row, 0), tp))
        return (row, len(line.encode("utf-8")))

    def rowcol_utf16(self, tp):
        row, col = self.rowcol(tp)
        line = self.substr(Region(self.text_point(row, 0), tp))
        return (row, len(line.encode("utf-16-le")) // 2)

    def text_point_utf8(self, row, col_utf8, clamp_column=False):
        start = self.text_point(row, 0)
        line = self.substr(self.line(start)).encode("utf-8")[:col_utf8]
        return start + len(line.decode("utf-8", errors="ignore"))

    def text_point_utf16(self, row, col_utf16, clamp_column=False):
        start = self.text_point(row, 0)
        line = self.substr(self.line(start)).encode("utf-16-le")[:2 * col_utf16]
        return start + len(line.decode("utf-16-le", errors="ignore"))

    # The view's geometry is the widget's: these answer a fixed font and an unscrolled view.
    # The view's geometry, as it last drew the text (layout: the whole text, (0, 0) at its first
    # char; window: the view on screen, gutter included).
    def line_height(self):
        return sublime_api.view_line_height(self.view_id)

    def em_width(self):
        return sublime_api.view_em_width(self.view_id)

    def viewport_position(self):
        return tuple(sublime_api.view_viewport_position(self.view_id))

    def set_viewport_position(self, xy, animate=True):
        sublime_api.view_set_viewport_position(self.view_id, list(xy))

    def viewport_extent(self):
        return tuple(sublime_api.view_viewport_extent(self.view_id))

    def layout_extent(self):
        return tuple(sublime_api.view_layout_extent(self.view_id))

    def text_to_layout(self, tp):
        return tuple(sublime_api.view_text_to_layout(self.view_id, int(tp)))

    def text_to_window(self, tp):
        return self.layout_to_window(self.text_to_layout(tp))

    def layout_to_text(self, vector):
        return sublime_api.view_layout_to_text(self.view_id, list(vector))

    def window_to_layout(self, vector):
        return tuple(sublime_api.view_window_to_layout(self.view_id, list(vector)))

    def layout_to_window(self, vector):
        return tuple(sublime_api.view_layout_to_window(self.view_id, list(vector)))

    def window_to_text(self, vector):
        return self.layout_to_text(self.window_to_layout(vector))

    def add_regions(self, key, regions, scope="", icon="", flags=0, annotations=None, annotation_color="",
                    on_navigate=None, on_close=None, **kwargs):
        """Marks regions (drawn with the scope's color, see ``DRAW_*``); they move with the text.
        ``annotations`` (minihtml, one per region) show at the right of their lines, their links
        call ``on_navigate(href)``. (``on_close`` is never called: annotations cannot be closed.)"""
        rows = [[r.a, r.b] for r in (_region(r) for r in regions)]
        _callbacks.pop(_region_callbacks.pop((self.view_id, str(key)), None), None)
        callback = None
        if annotations and on_navigate is not None:
            callback = _register_callbacks(("close",), navigate=on_navigate, close=on_close)
            _region_callbacks[(self.view_id, str(key))] = callback
        sublime_api.view_add_regions(self.view_id, str(key), rows, scope or "", icon or "", int(flags),
                                     [str(a) for a in (annotations or [])], annotation_color or "", callback)

    def get_regions(self, key):
        return [Region(a, b) for a, b in sublime_api.view_get_regions(self.view_id, str(key))]

    def erase_regions(self, key):
        _callbacks.pop(_region_callbacks.pop((self.view_id, str(key)), None), None)
        sublime_api.view_erase_regions(self.view_id, str(key))

    def set_status(self, key, value):
        sublime_api.view_set_status(self.view_id, str(key), str(value))

    def get_status(self, key):
        return sublime_api.view_get_status(self.view_id, str(key))

    def erase_status(self, key):
        sublime_api.view_erase_status(self.view_id, str(key))


def _point_of(x):
    """The point ``view.show`` scrolls to: a point, a region's start or a selection's first region."""
    if isinstance(x, int):
        return x
    if isinstance(x, Region):
        return x.begin()
    if isinstance(x, Selection):
        regions = list(x)
        return regions[0].begin() if regions else None
    if isinstance(x, (list, tuple)) and x:
        return _point_of(x[0])
    return None


class Sheet:
    """What a tab holds: a view (``TextSheet``), a plugin's minihtml (``HtmlSheet``) or a picture
    (``ImageSheet``). Its id is the id of the editor's document behind the tab."""

    def __init__(self, sheet_id):
        self.sheet_id = sheet_id

    def __eq__(self, rhs):
        return isinstance(rhs, Sheet) and self.sheet_id == rhs.sheet_id

    def __hash__(self):
        return self.sheet_id

    def __repr__(self):
        return "%s(%d)" % (type(self).__name__, self.sheet_id)

    def _tab(self):
        # The document behind the tab, through the view API (which answers for every sheet).
        return View(self.sheet_id)

    def id(self):
        return self.sheet_id

    def window(self):
        return self._tab().window()

    def view(self):
        """Its view: only a ``TextSheet`` has one."""
        return None

    def file_name(self):
        return self._tab().file_name()

    def group(self):
        window = self.window()
        return window.get_view_index(self._tab())[0] if window else None

    def is_semi_transient(self):
        return False

    def is_transient(self):
        """A preview (``TRANSIENT``): the next preview in its group takes its place."""
        return sublime_api.view_is_transient(self.sheet_id)

    def close(self, on_close=None):
        return self._tab().close(on_close)

    def name(self):
        """What its tab is called: the name given to it, its file's name, or ``untitled``."""
        tab = self._tab()
        file_name = tab.file_name()
        return tab.name() or (os.path.basename(file_name) if file_name else "untitled")

    def set_name(self, name):
        self._tab().set_name(name)

    def is_selected(self):
        window = self.window()
        return window is not None and self in window.selected_sheets()


class TextSheet(Sheet):
    def view(self):
        return View(self.sheet_id)


def _make_sheet(sheet_id):
    """The sheet of that id, of its kind (the editor says which)."""
    kind = sublime_api.view_sheet_kind(sheet_id)
    return {"html": HtmlSheet, "image": ImageSheet}.get(kind, TextSheet)(sheet_id)


class HtmlSheet(Sheet):
    def set_contents(self, contents):
        sublime_api.view_set_html_contents(self.sheet_id, contents)


class ImageSheet(Sheet):
    pass


# Phantom ids by (view id, key), and the callback id of each phantom with ``on_navigate``.
_phantoms = {}
_phantom_callbacks = {}
# The callback id of each region set with annotations and ``on_navigate``, by (view id, key).
_region_callbacks = {}


class Phantom:
    """minihtml shown in the text, after the end of ``region``'s line (``layout`` is
    ``LAYOUT_INLINE``, ``LAYOUT_BELOW`` or ``LAYOUT_BLOCK``; all are drawn there for now)."""

    def __init__(self, region, content, layout, on_navigate=None):
        self.region = region
        self.content = content
        self.layout = layout
        self.on_navigate = on_navigate
        self.id = None

    def __eq__(self, rhs):
        return (isinstance(rhs, Phantom) and self.region == rhs.region and self.content == rhs.content
                and self.layout == rhs.layout)

    def __repr__(self):
        return "Phantom(%r, %r, %r)" % (self.region, self.content, self.layout)

    def to_tuple(self):
        """What identifies it in a set (a phantom is mutable, so not itself)."""
        return (self.region.to_tuple(), self.content, self.layout, self.on_navigate)


class PhantomSet:
    def __init__(self, view, key=""):
        self.view = view
        self.key = key
        self.phantoms = []

    def __del__(self):
        for phantom in self.phantoms:
            try:
                self.view.erase_phantom_by_id(phantom.id)
            except Exception:
                pass

    def update(self, phantoms):
        """Shows ``phantoms`` instead of the current ones: a phantom equal to one shown (where
        edits moved it, same content and layout) keeps it; the others are added or erased."""
        for old in self.phantoms:
            where = self.view.query_phantom(old.id) if old.id is not None else []
            if where:
                old.region = where[0]
            else:
                old.id = None
        kept = set()
        for new in phantoms:
            same = next((old for old in self.phantoms
                         if old.id is not None and old.id not in kept and old == new), None)
            if same is not None:
                new.id = same.id
                kept.add(same.id)
            else:
                new.id = self.view.add_phantom(self.key, new.region, new.content, new.layout, new.on_navigate)
        for old in self.phantoms:
            if old.id is not None and old.id not in kept:
                self.view.erase_phantom_by_id(old.id)
        self.phantoms = list(phantoms)


class Html:
    def __init__(self, text):
        self.text = text

    def __repr__(self):
        return "Html(%r)" % self.text


class CompletionItem:
    """A completion a plugin offers (``on_query_completions``), shown in the auto-complete list."""

    def __init__(self, trigger, annotation="", completion="", completion_format=COMPLETION_FORMAT_TEXT,
                 kind=KIND_AMBIGUOUS, details="", flags=0):
        self.trigger = trigger
        self.annotation = annotation
        self.completion = completion
        self.completion_format = completion_format
        self.kind = kind
        self.details = details
        self.flags = flags

    def __repr__(self):
        return "CompletionItem(%r, %r)" % (self.trigger, self.completion)

    @classmethod
    def snippet_completion(cls, trigger, snippet, annotation="", kind=KIND_SNIPPET, details=""):
        return cls(trigger, annotation, snippet, COMPLETION_FORMAT_SNIPPET, kind, details)

    @classmethod
    def command_completion(cls, trigger, command, args={}, annotation="", kind=KIND_AMBIGUOUS, details=""):
        return cls(trigger, annotation, format_command(command, args), COMPLETION_FORMAT_COMMAND, kind, details)


class CompletionList:
    """Completions an ``on_query_completions`` returns before it has them: the list shows them
    once ``set_completions`` is called (from any thread)."""

    _lock = threading.Lock()
    _next_id = 0

    def __init__(self, completions=None, flags=0):
        self.completions = completions
        self.flags = flags
        self._id = None

    def _wait(self):
        """The editor waits for this list: its id, or None when the completions are already here."""
        with CompletionList._lock:
            if self.completions is not None:
                return None
            CompletionList._next_id += 1
            self._id = CompletionList._next_id
            return self._id

    def set_completions(self, completions, flags=0):
        with CompletionList._lock:
            self.completions = completions
            self.flags = flags
            list_id, self._id = self._id, None
        if list_id is not None:
            sublime_api.completion_list_set(list_id, _completions_json(completions), int(flags))


def _kind_json(kind):
    if isinstance(kind, (list, tuple)) and len(kind) >= 3:
        return [int(kind[0]), str(kind[1]), str(kind[2])]
    return [KIND_ID_AMBIGUOUS, "", ""]


def _completions_json(completions):
    """A plugin's completions as the editor reads them: strings and ``[trigger, contents]`` as
    they are, ``CompletionItem``s as objects."""
    found = []
    for item in completions or ():
        if isinstance(item, CompletionItem):
            found.append({
                "trigger": str(item.trigger),
                "annotation": str(item.annotation or ""),
                "contents": str(item.completion or item.trigger),
                "format": int(item.completion_format),
                "kind": _kind_json(item.kind),
                "details": str(item.details or ""),
                "flags": int(item.flags or 0),
            })
        elif isinstance(item, str):
            found.append(item)
        elif isinstance(item, (list, tuple)) and item:
            found.append([str(part) for part in item[:2]])
    return found




class Window:
    """A window of the editor. Its calls name it (``_window_arg``): the editor answers them about
    this window, whichever is active."""

    def __init__(self, window_id):
        self.window_id = window_id

    def _window_arg(self):
        return {"__window__": self.window_id}

    def __eq__(self, rhs):
        return isinstance(rhs, Window) and self.window_id == rhs.window_id

    def __hash__(self):
        return self.window_id

    def __bool__(self):
        return self.window_id != 0

    def __repr__(self):
        return "Window(%d)" % self.window_id

    def id(self):
        return self.window_id

    def is_valid(self):
        return sublime_api.window_is_valid(self.window_id)

    def new_window(self):
        """Not Sublime's: a plugin opens a window with ``sublime.run_command("new_window")``."""
        run_command("new_window")
        return active_window()

    def settings(self):
        return Settings(["window", self.window_id])

    def active_view(self):
        view_id = sublime_api.window_active_view(self._window_arg())
        return View(view_id) if view_id else None

    def views(self):
        return [View(view_id) for view_id in sublime_api.window_views(self._window_arg())]

    def num_groups(self):
        return sublime_api.window_num_groups(self._window_arg())

    def active_group(self):
        return sublime_api.window_active_group(self._window_arg())

    def focus_group(self, group):
        sublime_api.window_focus_group(group, self._window_arg())

    def active_view_in_group(self, group):
        view_id = sublime_api.window_active_view_in_group(group, self._window_arg())
        return View(view_id) if view_id else None

    def views_in_group(self, group):
        return [View(view_id) for view_id in sublime_api.window_views_in_group(group, self._window_arg())]

    def num_views_in_group(self, group):
        return len(self.views_in_group(group))

    def num_sheets_in_group(self, group):
        return len(self.sheets_in_group(group))

    def file_history(self):
        """The files opened recently, newest first (File > Open Recent); every window shares it."""
        return sublime_api.window_file_history(self._window_arg())

    def template_settings(self):
        """The settings a new window copies: here the window's own settings."""
        return self.settings()

    def get_view_index(self, view):
        if view is None:
            return (-1, -1)
        return tuple(sublime_api.window_get_view_index(view.id(), self._window_arg()))

    def focus_view(self, view):
        sublime_api.window_focus_view(view.id(), self._window_arg())

    def new_file(self, flags=0, syntax=""):
        view = View(sublime_api.window_new_file(self._window_arg()))
        if syntax:
            view.assign_syntax(syntax)
        return view

    def open_file(self, fname, flags=0, group=-1):
        if flags & ENCODED_POSITION:
            match = re.match(r"^(.*?)(?::(\d+))?(?::(\d+))?$", fname)
            fname, row, col = match.group(1), match.group(2), match.group(3)
        else:
            row = col = None
        if 0 <= group < self.num_groups():
            self.focus_group(group)
        open_view = self.find_open_file(fname) if flags & FORCE_CLONE else None
        if open_view is not None:
            # ``FORCE_CLONE``: a new view of the open file (``clone_file``), not the open one.
            self.focus_view(open_view)
            self.run_command("clone_file")
            view_id = self.active_view().id()
        else:
            view_id = sublime_api.window_open_file(fname, int(flags), self._window_arg())
        if not view_id:
            return None
        view = View(view_id)
        if row:
            point = view.text_point(int(row) - 1, int(col or 1) - 1)
            view.sel().clear()
            view.sel().add(Region(point))
        return view

    def find_open_file(self, fname):
        view_id = sublime_api.window_find_open_file(fname, self._window_arg())
        return View(view_id) if view_id else None

    def run_command(self, cmd, args=None):
        sublime_api.run_command("window", self.window_id, cmd, args)

    def create_output_panel(self, name, unlisted=False):
        """The view of the output panel ``name``, created (or emptied) now. Show it with
        ``run_command("show_panel", {"panel": "output." + name})``."""
        return View(sublime_api.window_create_output_panel(self.window_id, name, bool(unlisted), self._window_arg()))

    def get_output_panel(self, name):
        return self.create_output_panel(name)

    def find_output_panel(self, name):
        view_id = sublime_api.window_find_output_panel(self.window_id, name, self._window_arg())
        return View(view_id) if view_id else None

    def create_io_panel(self, name, on_input, unlisted=False):
        """An output panel and the field that types into its process: ``(output, input)``.
        Enter calls ``on_input(text)`` and keeps the field open; ``input`` is ``None`` when
        ``on_input`` is ``None``."""
        callback = _register_callbacks((), input=on_input) if on_input is not None else None
        output, field = sublime_api.window_create_io_panel(
            self.window_id, name, bool(unlisted), callback, self._window_arg())
        return View(output), (View(field) if field else None)

    def find_io_panel(self, name):
        output, field = sublime_api.window_find_io_panel(self.window_id, name, self._window_arg())
        return (View(output) if output else None), (View(field) if field else None)

    def destroy_output_panel(self, name):
        sublime_api.window_destroy_output_panel(self.window_id, name, self._window_arg())

    def active_panel(self):
        return sublime_api.window_active_panel(self.window_id, self._window_arg())

    def panels(self):
        return sublime_api.window_panels(self.window_id, self._window_arg())

    def show_quick_panel(self, items, on_select, flags=0, selected_index=-1, on_highlight=None, placeholder=None, _input=None):
        """Shows a list to pick from; ``on_select`` gets the item's index, or -1 when cancelled.
        ``_input`` (input handlers only, ``sublime_plugin``): the palette's breadcrumb and ``on_back``."""
        def select(index, event=None):
            if on_select is None:
                return
            if flags & WANT_EVENT:
                on_select(index, event or {"modifier_keys": {}})
            else:
                on_select(index)
        on_back = (_input or {}).get("on_back")
        callback = _register_callbacks(("select", "back"), select=select, highlight=on_highlight, back=on_back)
        rows = [_quick_panel_item(item) for item in items]
        sublime_api.window_show_quick_panel(
            self.window_id, rows, flags, selected_index, placeholder or "", callback, on_highlight is not None,
            _input_panel_info(_input), self._window_arg())

    def show_input_panel(self, caption, initial_text, on_done, on_change, on_cancel, _input=None):
        """A one-line text field at the bottom. Returns its view. ``_input``: see ``show_quick_panel``."""
        on_back = (_input or {}).get("on_back")
        def done(text, event=None):
            if on_done is None:
                return
            if _input is not None:
                on_done(text, event or {"modifier_keys": {}})
            else:
                on_done(text)

        callback = _register_callbacks(
            ("done", "cancel", "back"), done=done, change=on_change, cancel=on_cancel, back=on_back
        )
        return View(sublime_api.window_show_input_panel(
            self.window_id, str(caption), str(initial_text), callback, on_change is not None,
            _input_panel_info(_input), self._window_arg()))

    def _set_input_preview(self, text, html):
        """An input handler's ``preview`` in the panel it asks in (``sublime_plugin``)."""
        sublime_api.window_set_input_preview(self.window_id, str(text), bool(html), self._window_arg())

    def status_message(self, msg):
        status_message(msg)

    def folders(self):
        return sublime_api.window_folders(self._window_arg())

    def project_file_name(self):
        return sublime_api.window_project_file_name(self._window_arg())

    def workspace_file_name(self):
        return sublime_api.window_workspace_file_name(self._window_arg())

    def project_data(self):
        return sublime_api.window_project_data(self._window_arg())

    def set_project_data(self, data):
        sublime_api.window_set_project_data(data, self._window_arg())

    def layout(self):
        return sublime_api.window_get_layout(self._window_arg())

    def get_layout(self):
        return self.layout()

    def set_layout(self, layout):
        """``{"cols": [...], "rows": [...], "cells": [[x1, y1, x2, y2], ...]}``, one cell per group."""
        sublime_api.window_set_layout(layout, self._window_arg())

    def active_sheet(self):
        view = self.active_view()
        return view.sheet() if view else None

    def active_sheet_in_group(self, group):
        view = self.active_view_in_group(group)
        return view.sheet() if view else None

    def sheets(self):
        return [_make_sheet(sheet_id) for sheet_id in sublime_api.window_sheets(self._window_arg())]

    def sheets_in_group(self, group):
        return [_make_sheet(sheet_id)
                for sheet_id in sublime_api.window_sheets_in_group(group, self._window_arg())]

    def selected_sheets(self):
        """The selected sheets of the focused group (several when tabs are multi-selected)."""
        return self.selected_sheets_in_group(self.active_group())

    def selected_sheets_in_group(self, group):
        return [_make_sheet(sheet_id)
                for sheet_id in sublime_api.window_selected_sheets_in_group(int(group), self._window_arg())]

    def transient_sheet_in_group(self, group):
        view = self.transient_view_in_group(group)
        return view.sheet() if view is not None else None

    def transient_view_in_group(self, group):
        view_id = sublime_api.window_transient_view_in_group(int(group), self._window_arg())
        return View(view_id) if view_id else None

    def focus_sheet(self, sheet):
        if sheet:
            self.focus_view(sheet._tab())

    def select_sheets(self, sheets):
        """Makes ``sheets`` the selected sheets of their groups (shown side by side)."""
        ids = [sheet.id() for sheet in sheets if sheet]
        if ids:
            sublime_api.window_select_sheets(ids, self._window_arg())

    def get_sheet_index(self, sheet):
        return self.get_view_index(sheet._tab()) if sheet else (-1, -1)

    def set_view_index(self, view, group, index):
        if view is not None and 0 <= group < self.num_groups():
            sublime_api.window_set_view_index(view.id(), group, index if index >= 0 else 1 << 31, self._window_arg())

    def set_sheet_index(self, sheet, group, index):
        if sheet:
            self.set_view_index(sheet._tab(), group, index)

    def move_sheets_to_group(self, sheets, group, insertion_idx=-1, select=True):
        views = [sheet._tab() for sheet in sheets if sheet]
        for offset, view in enumerate(views):
            self.set_view_index(view, group, insertion_idx + offset if insertion_idx >= 0 else -1)
        if select and views:
            self.focus_view(views[0])

    def new_html_sheet(self, name, contents, flags=0, group=-1):
        """A read-only tab that shows the minihtml ``contents``."""
        view_id = sublime_api.window_new_html_sheet(self.window_id, str(name), str(contents), int(group), self._window_arg())
        return HtmlSheet(view_id)

    def promote_sheet(self, sheet):
        pass

    def lookup_symbol_in_index(self, symbol):
        return self.symbol_locations(symbol, SYMBOL_SOURCE_INDEX, SYMBOL_TYPE_DEFINITION)

    def lookup_symbol_in_open_files(self, symbol):
        return self.symbol_locations(symbol, SYMBOL_SOURCE_OPEN_FILES, SYMBOL_TYPE_DEFINITION)

    def lookup_references_in_index(self, symbol):
        return self.symbol_locations(symbol, SYMBOL_SOURCE_INDEX, SYMBOL_TYPE_REFERENCE)

    def lookup_references_in_open_files(self, symbol):
        return self.symbol_locations(symbol, SYMBOL_SOURCE_OPEN_FILES, SYMBOL_TYPE_REFERENCE)

    def symbol_locations(self, sym, source=SYMBOL_SOURCE_ANY, type=SYMBOL_TYPE_ANY, kind_id=KIND_ID_AMBIGUOUS,
                         kind_letter=""):
        found = [SymbolLocation(
            location["path"], location["display_name"], location["row"], location["col"],
            location["syntax"], location["type"],
            (location["kind_id"], location["kind_letter"], location["kind_description"]))
            for location in sublime_api.window_symbol_locations(str(sym), int(source), int(type), self._window_arg())]
        if kind_id != KIND_ID_AMBIGUOUS:
            found = [location for location in found if location.kind[0] == kind_id]
        if kind_letter:
            found = [location for location in found if location.kind[1] == kind_letter]
        return found

    def is_sidebar_visible(self):
        return sublime_api.window_is_ui_visible("side_bar", self._window_arg())

    def set_sidebar_visible(self, flag, animate=True):
        sublime_api.window_set_ui_visible("side_bar", bool(flag), self._window_arg())

    def is_minimap_visible(self):
        return sublime_api.window_is_ui_visible("minimap", self._window_arg())

    def set_minimap_visible(self, flag):
        sublime_api.window_set_ui_visible("minimap", bool(flag), self._window_arg())

    def is_status_bar_visible(self):
        return sublime_api.window_is_ui_visible("status_bar", self._window_arg())

    def set_status_bar_visible(self, flag):
        sublime_api.window_set_ui_visible("status_bar", bool(flag), self._window_arg())

    def get_tabs_visible(self):
        return sublime_api.window_is_ui_visible("tabs", self._window_arg())

    def set_tabs_visible(self, flag):
        sublime_api.window_set_ui_visible("tabs", bool(flag), self._window_arg())

    def is_menu_visible(self):
        return sublime_api.window_is_ui_visible("menu", self._window_arg())

    def set_menu_visible(self, flag):
        sublime_api.window_set_ui_visible("menu", bool(flag), self._window_arg())

    def bring_to_front(self):
        pass

    def hwnd(self):
        return 0

    def extract_variables(self):
        return sublime_api.window_extract_variables(self._window_arg())


class Edit:
    """The token a TextCommand receives; edits are only allowed while it runs."""

    def __init__(self, token):
        self.edit_token = token

    def __repr__(self):
        return "Edit(%d)" % self.edit_token
