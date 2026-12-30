#!/usr/bin/env python3
"""Generate high-resolution action and common icons (128x128).

The original muCommander button icon sets (`images/action`, `images/common`)
were tiny 16x16 bitmaps; this script redraws them as clean vector art with a
consistent flat palette. Run from the repo root:
  python3 scripts/gen-action-icons.py
Requires rsvg-convert (librsvg).
"""
import os
import subprocess
import tempfile

ACTION_OUT = "crates/mc-gui/assets/action"
COMMON_OUT = "crates/mc-gui/assets/common"


def svg(body, defs=""):
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" '
        'width="128" height="128"><defs>'
        '<linearGradient id="blue" x1="0" y1="0" x2="0" y2="1">'
        '<stop offset="0" stop-color="#60A5FA"/><stop offset="1" stop-color="#2563EB"/>'
        '</linearGradient>'
        '<linearGradient id="amber" x1="0" y1="0" x2="0" y2="1">'
        '<stop offset="0" stop-color="#FCD34D"/><stop offset="1" stop-color="#F59E0B"/>'
        '</linearGradient>'
        f'{defs}</defs>{body}</svg>'
    )


def doc(x=0, y=0, sx=1.0, sy=None, fill="#FFFFFF", stroke="#94A3B8", extra=""):
    sy = sx if sy is None else sy
    tr = f'translate({x} {y}) scale({sx} {sy})'
    return (
        f'<g transform="{tr}">{extra}'
        f'<path d="M28 14 Q28 8 34 8 H78 L102 32 V112 Q102 120 94 120 H34 '
        f'Q28 120 28 114 Z" fill="{fill}" stroke="{stroke}" stroke-width="4"/>'
        f'<path d="M78 8 L102 32 H86 Q78 32 78 26 Z" fill="#D7E1ED" '
        f'stroke="{stroke}" stroke-width="4" stroke-linejoin="round"/>'
        '</g>'
    )


def badge(cx, cy, r, fill, body):
    return f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="{fill}"/>{body}'


def arrow(cx, cy, size, color, direction="left"):
    """Bold chevron/arrow centered at cx, cy."""
    if direction == "left":
        pts = f"{cx + size * 0.45},{cy - size} {cx - size * 0.45},{cy} {cx + size * 0.45},{cy + size}"
    elif direction == "right":
        pts = f"{cx - size * 0.45},{cy - size} {cx + size * 0.45},{cy} {cx - size * 0.45},{cy + size}"
    elif direction == "up":
        pts = f"{cx - size},{cy + size * 0.45} {cx},{cy - size * 0.45} {cx + size},{cy + size * 0.45}"
    else:
        pts = f"{cx - size},{cy - size * 0.45} {cx},{cy + size * 0.45} {cx + size},{cy - size * 0.45}"
    return (
        f'<polyline points="{pts}" fill="none" stroke="{color}" stroke-width="14" '
        'stroke-linecap="round" stroke-linejoin="round"/>'
    )


def folder(x=0, y=0, scale=1.0, badge_body=""):
    return (
        f'<g transform="translate({x} {y}) scale({scale})">'
        '<path d="M12 36 Q12 26 22 26 H48 L58 40 H106 Q116 40 116 50 V102 Q116 112 106 112 '
        'H22 Q12 112 12 102 Z" fill="#D97706"/>'
        '<path d="M12 50 Q12 42 22 42 H106 Q116 42 116 52 V102 Q116 112 106 112 H22 '
        'Q12 112 12 102 Z" fill="url(#amber)" stroke="#D97706" stroke-width="4"/>'
        f'{badge_body}</g>'
    )


def window(x=14, y=18, w=100, h=92, header="#60A5FA", body="#FFFFFF"):
    return (
        f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="12" fill="{body}" '
        'stroke="#475569" stroke-width="4"/>'
        f'<path d="M{x} {y + 12} Q{x} {y} {x + 12} {y} H{x + w - 12} Q{x + w} {y} {x + w} {y + 12} '
        f'V{y + 30} H{x} Z" fill="{header}"/>'
        f'<circle cx="{x + 14}" cy="{y + 15}" r="4" fill="#FFFFFF" opacity="0.9"/>'
        f'<circle cx="{x + 27}" cy="{y + 15}" r="4" fill="#FFFFFF" opacity="0.9"/>'
    )


def pencil(x=0, y=0, rot=0):
    return (
        f'<g transform="rotate({rot} 64 64) translate({x} {y})">'
        '<rect x="56" y="14" width="16" height="64" rx="5" fill="#FBBF24" stroke="#D97706" '
        'stroke-width="4"/>'
        '<rect x="53" y="78" width="22" height="14" rx="4" fill="#94A3B8"/>'
        '<path d="M53 92 H75 L66 116 Q64 122 62 116 Z" fill="#FDE68A" stroke="#D97706" '
        'stroke-width="4" stroke-linejoin="round"/>'
        '<path d="M64 104 V116" stroke="#334155" stroke-width="4" stroke-linecap="round"/>'
        '</g>'
    )


def trash(color="#3B82F6", mark=""):
    return (
        f'<path d="M36 38 H92 L86 110 Q86 116 80 116 H48 Q42 116 42 110 Z" {("fill=" + chr(34) + color + chr(34)) if False else f"fill=\"{color}\""} '
        'stroke="#334155" stroke-width="4" stroke-linejoin="round"/>'
        '<rect x="26" y="30" width="76" height="12" rx="6" fill="#334155"/>'
        '<rect x="50" y="18" width="28" height="13" rx="4" fill="#64748B"/>'
        '<rect x="52" y="52" width="7" height="44" rx="3.5" fill="#FFFFFF" opacity="0.75"/>'
        '<rect x="69" y="52" width="7" height="44" rx="3.5" fill="#FFFFFF" opacity="0.75"/>'
        f'{mark}'
    )


A = {}

# Navigation / tabs / windows
A["GoBack.png"] = svg(
    '<rect x="10" y="10" width="108" height="108" rx="28" fill="url(#blue)" '
    'stroke="#1D4ED8" stroke-width="4"/>'
    + arrow(68, 64, 24, "#FFFFFF", "left")
)
A["GoForward.png"] = svg(
    '<rect x="10" y="10" width="108" height="108" rx="28" fill="url(#blue)" '
    'stroke="#1D4ED8" stroke-width="4"/>'
    + arrow(60, 64, 24, "#FFFFFF", "right")
)
A["GoToParent.png"] = svg(
    folder(10, 20, 0.92,
           '<circle cx="64" cy="78" r="25" fill="#2563EB" stroke="#FFFFFF" stroke-width="5"/>'
           + arrow(64, 78, 13, "#FFFFFF", "up"))
)
A["GoToHome.png"] = svg(
    '<path d="M18 62 L64 20 L110 62" fill="none" stroke="#1D4ED8" stroke-width="10" '
    'stroke-linecap="round" stroke-linejoin="round"/>'
    '<path d="M30 58 V104 Q30 112 38 112 H90 Q98 112 98 104 V58" fill="#FDE68A" '
    'stroke="#D97706" stroke-width="5"/>'
    '<rect x="52" y="76" width="24" height="36" rx="5" fill="#D97706"/>'
    '<circle cx="72" cy="94" r="3.5" fill="#FDE68A"/>'
)
A["NewTab.png"] = svg(
    '<path d="M14 48 Q14 26 36 26 H66 L82 44 H104 Q114 44 114 54 V94 Q114 114 94 114 '
    'H34 Q14 114 14 94 Z" fill="#DBEAFE" stroke="#2563EB" stroke-width="5"/>'
    '<circle cx="92" cy="88" r="26" fill="#22C55E" stroke="#FFFFFF" stroke-width="4"/>'
    '<path d="M92 74 V102 M78 88 H106" stroke="#FFFFFF" stroke-width="10" '
    'stroke-linecap="round"/>'
)
A["NewWindow.png"] = svg(
    window()
    + '<circle cx="94" cy="94" r="26" fill="#22C55E" stroke="#FFFFFF" stroke-width="4"/>'
    + '<path d="M94 80 V108 M80 94 H108" stroke="#FFFFFF" stroke-width="10" '
      'stroke-linecap="round"/>'
)
A["SwapFolders.png"] = svg(
    folder(8, 16, 0.72,
           '<circle cx="72" cy="72" r="21" fill="#2563EB" stroke="#FFFFFF" stroke-width="4"/>'
           + arrow(72, 72, 11, "#FFFFFF", "right"))
    + folder(42, 44, 0.72)
    + '<path d="M24 104 C44 122 84 122 104 104" fill="none" stroke="#2563EB" '
      'stroke-width="7" stroke-linecap="round"/>'
)
A["SetSameFolder.png"] = svg(
    folder(10, 22, 0.85,
           '<circle cx="64" cy="78" r="23" fill="#2563EB" stroke="#FFFFFF" stroke-width="4"/>'
           '<path d="M50 78 H78 M64 64 V92" stroke="#FFFFFF" stroke-width="9" '
           'stroke-linecap="round"/>')
)
A["CloseWindow.png"] = svg(
    window(body="#F8FAFC")
    + '<circle cx="92" cy="92" r="27" fill="#EF4444" stroke="#FFFFFF" stroke-width="4"/>'
    + '<path d="M82 82 L102 102 M102 82 L82 102" stroke="#FFFFFF" stroke-width="9" '
      'stroke-linecap="round"/>'
)

# File operations
A["Copy.png"] = svg(
    doc(4, 4, 0.78)
    + doc(26, 22, 0.78)
    + '<circle cx="92" cy="88" r="25" fill="#2563EB" stroke="#FFFFFF" stroke-width="4"/>'
    + '<path d="M80 88 H104 M92 76 V100" stroke="#FFFFFF" stroke-width="9" '
      'stroke-linecap="round"/>'
)
A["LocalCopy.png"] = svg(
    doc(4, 4, 0.78)
    + doc(26, 22, 0.78)
    + '<circle cx="94" cy="92" r="24" fill="#22C55E" stroke="#FFFFFF" stroke-width="4"/>'
    + '<polyline points="82,92 91,101 107,83" fill="none" stroke="#FFFFFF" stroke-width="9" '
      'stroke-linecap="round" stroke-linejoin="round"/>'
)
A["Move.png"] = svg(
    doc(4, 6, 0.78, fill="#F8FAFC")
    + '<path d="M46 98 H108" stroke="#2563EB" stroke-width="10" stroke-linecap="round"/>'
    + '<polyline points="88,70 118,98 88,126" fill="none" stroke="#2563EB" stroke-width="10" '
      'stroke-linecap="round" stroke-linejoin="round"/>'
)
A["Rename.png"] = svg(
    doc(0, 6, 0.82,
        extra='<rect x="42" y="52" width="40" height="8" rx="4" fill="#94A3B8"/>'
              '<rect x="42" y="68" width="28" height="8" rx="4" fill="#CBD5E1"/>')
    + pencil(10, 10, 38)
)
A["Delete.png"] = svg(trash())
A["PermanentDelete.png"] = svg(
    '<g transform="translate(64 64) scale(0.9) translate(-64 -64)">'
    + trash("#EF4444")
    + '</g>'
    + '<path d="M38 38 L90 90 M90 38 L38 90" stroke="#B91C1C" stroke-width="10" '
      'stroke-linecap="round" opacity="0.85"/>'
)
A["Mkdir.png"] = svg(
    folder(8, 22, 0.9)
    + '<circle cx="92" cy="90" r="27" fill="#22C55E" stroke="#FFFFFF" stroke-width="4"/>'
    + '<path d="M92 76 V104 M78 90 H106" stroke="#FFFFFF" stroke-width="10" '
      'stroke-linecap="round"/>'
)
A["Mkfile.png"] = svg(
    doc(6, 4, 0.85)
    + '<circle cx="94" cy="92" r="27" fill="#22C55E" stroke="#FFFFFF" stroke-width="4"/>'
    + '<path d="M94 78 V106 M80 92 H108" stroke="#FFFFFF" stroke-width="10" '
      'stroke-linecap="round"/>'
)
A["Pack.png"] = svg(
    '<polygon points="18,42 40,18 108,18 106,42" fill="#F6D7A8" stroke="#B27A3E" '
    'stroke-width="4" stroke-linejoin="round"/>'
    '<rect x="16" y="42" width="92" height="72" rx="8" fill="#D9A05B" stroke="#B27A3E" '
    'stroke-width="4"/>'
    '<rect x="54" y="18" width="18" height="96" fill="#F4E3C6" opacity="0.9"/>'
    '<circle cx="94" cy="94" r="24" fill="#2563EB" stroke="#FFFFFF" stroke-width="4"/>'
    + arrow(94, 94, 10, "#FFFFFF", "down")
)
A["Unpack.png"] = svg(
    '<path d="M20 54 L64 32 L108 54 V104 Q108 112 100 112 H28 Q20 112 20 104 Z" '
    'fill="#D9A05B" stroke="#B27A3E" stroke-width="4"/>'
    '<path d="M20 54 L64 76 L108 54" fill="none" stroke="#B27A3E" stroke-width="4"/>'
    '<circle cx="94" cy="92" r="24" fill="#2563EB" stroke="#FFFFFF" stroke-width="4"/>'
    + arrow(94, 92, 10, "#FFFFFF", "up")
)

# Selection / view
A["MarkGroup.png"] = svg(
    '<rect x="18" y="18" width="92" height="92" rx="22" fill="#DCFCE7" stroke="#22C55E" '
    'stroke-width="7"/>'
    '<polyline points="38,66 56,84 92,44" fill="none" stroke="#16A34A" stroke-width="13" '
    'stroke-linecap="round" stroke-linejoin="round"/>'
)
A["UnmarkGroup.png"] = svg(
    '<rect x="18" y="18" width="92" height="92" rx="22" fill="#F1F5F9" stroke="#94A3B8" '
    'stroke-width="7"/>'
    '<path d="M36 36 L92 92 M92 36 L36 92" stroke="#EF4444" stroke-width="12" '
    'stroke-linecap="round"/>'
)
A["View.png"] = svg(
    '<path d="M8 64 Q64 12 120 64 Q64 116 8 64 Z" fill="#EFF6FF" stroke="#2563EB" '
    'stroke-width="6" stroke-linejoin="round"/>'
    '<circle cx="64" cy="64" r="24" fill="#60A5FA" stroke="#1D4ED8" stroke-width="5"/>'
    '<circle cx="58" cy="58" r="8" fill="#FFFFFF" opacity="0.85"/>'
)
A["Edit.png"] = svg(
    doc(0, 4, 0.82,
        extra='<rect x="42" y="50" width="38" height="8" rx="4" fill="#94A3B8"/>'
              '<rect x="42" y="68" width="30" height="8" rx="4" fill="#CBD5E1"/>')
    + pencil(6, 6, 36)
)
A["Find.png"] = svg(
    '<circle cx="54" cy="54" r="34" fill="#EFF6FF" stroke="#2563EB" stroke-width="10"/>'
    '<circle cx="54" cy="54" r="21" fill="#BFDBFE" opacity="0.65"/>'
    '<path d="M80 80 L110 110" stroke="#1D4ED8" stroke-width="14" stroke-linecap="round"/>'
)
A["Refresh.png"] = svg(
    '<path d="M104 42 A46 46 0 0 0 20 56" fill="none" stroke="#2563EB" stroke-width="12" '
    'stroke-linecap="round"/>'
    '<polyline points="98,16 106,46 76,44" fill="none" stroke="#2563EB" stroke-width="12" '
    'stroke-linecap="round" stroke-linejoin="round"/>'
    '<path d="M24 86 A46 46 0 0 0 108 72" fill="none" stroke="#60A5FA" stroke-width="12" '
    'stroke-linecap="round"/>'
    '<polyline points="30,112 22,82 52,84" fill="none" stroke="#60A5FA" stroke-width="12" '
    'stroke-linecap="round" stroke-linejoin="round"/>'
)
A["Stop.png"] = svg(
    '<rect x="20" y="20" width="88" height="88" rx="22" fill="#EF4444" stroke="#B91C1C" '
    'stroke-width="5"/>'
    '<rect x="40" y="40" width="48" height="48" rx="8" fill="#FFFFFF"/>'
)

# Preferences / system
A["ShowPreferences.png"] = svg(
    '<path d="M64 10 L76 22 L94 16 L98 34 L116 42 L108 58 L116 78 L98 86 L94 106 '
    'L76 100 L64 114 L52 100 L34 106 L30 86 L12 78 L20 58 L12 42 L30 34 L34 16 '
    'L52 22 Z" fill="#CBD5E1" stroke="#475569" stroke-width="5" stroke-linejoin="round"/>'
    '<circle cx="64" cy="62" r="22" fill="#EFF6FF" stroke="#475569" stroke-width="5"/>'
    '<circle cx="64" cy="62" r="9" fill="#2563EB"/>'
)
A["ToggleTerminal.png"] = svg(
    '<rect x="10" y="18" width="108" height="92" rx="14" fill="#0F172A" stroke="#334155" '
    'stroke-width="4"/>'
    '<path d="M26 44 L44 60 L26 76" fill="none" stroke="#22C55E" stroke-width="8" '
    'stroke-linecap="round" stroke-linejoin="round"/>'
    '<rect x="54" y="70" width="34" height="7" rx="3.5" fill="#E2E8F0"/>'
)
A["RunCommand.png"] = svg(
    '<rect x="10" y="18" width="108" height="92" rx="14" fill="#F8FAFC" stroke="#475569" '
    'stroke-width="5"/>'
    '<path d="M22 42 L42 60 L22 78" fill="none" stroke="#2563EB" stroke-width="8" '
    'stroke-linecap="round" stroke-linejoin="round"/>'
    '<rect x="52" y="72" width="38" height="8" rx="4" fill="#94A3B8"/>'
)
A["ShowFileProperties.png"] = svg(
    doc(4, 4, 0.88,
        extra='<rect x="38" y="56" width="48" height="8" rx="4" fill="#CBD5E1"/>'
              '<rect x="38" y="74" width="42" height="8" rx="4" fill="#CBD5E1"/>')
    + '<circle cx="88" cy="88" r="25" fill="#2563EB" stroke="#FFFFFF" stroke-width="4"/>'
    + '<circle cx="88" cy="77" r="4" fill="#FFFFFF"/>'
    + '<rect x="85" y="84" width="6" height="18" rx="3" fill="#FFFFFF"/>'
)
A["RevealInDesktop.png"] = svg(
    '<rect x="8" y="22" width="82" height="60" rx="10" fill="#E0F2FE" stroke="#2563EB" '
    'stroke-width="5"/>'
    '<rect x="34" y="84" width="30" height="8" rx="4" fill="#1D4ED8"/>'
    '<rect x="22" y="92" width="54" height="8" rx="4" fill="#60A5FA"/>'
    + folder(54, 46, 0.62)
)
A["ReportBug.png"] = svg(
    '<ellipse cx="64" cy="72" rx="36" ry="42" fill="#EF4444" stroke="#991B1B" stroke-width="5"/>'
    '<path d="M64 30 V114" stroke="#991B1B" stroke-width="5"/>'
    '<circle cx="64" cy="36" r="18" fill="#334155"/>'
    '<path d="M18 46 L40 58 M18 82 L36 80 M18 108 L38 98" stroke="#334155" stroke-width="8" '
    'stroke-linecap="round"/>'
    '<path d="M110 46 L88 58 M110 82 L92 80 M110 108 L90 98" stroke="#334155" stroke-width="8" '
    'stroke-linecap="round"/>'
    '<circle cx="48" cy="58" r="6" fill="#FFFFFF"/>'
)

# Bookmarks / credentials / server / email
A["AddBookmark.png"] = svg(
    '<path d="M26 14 H86 Q94 14 94 22 V114 L60 92 L26 114 V22 Q26 14 26 14 Z" '
    'fill="#F59E0B" stroke="#B45309" stroke-width="5" stroke-linejoin="round"/>'
    '<circle cx="88" cy="88" r="26" fill="#22C55E" stroke="#FFFFFF" stroke-width="4"/>'
    '<path d="M88 74 V102 M74 88 H102" stroke="#FFFFFF" stroke-width="10" '
    'stroke-linecap="round"/>'
)
A["EditBookmarks.png"] = svg(
    '<path d="M26 14 H86 Q94 14 94 22 V114 L60 92 L26 114 V22 Q26 14 26 14 Z" '
    'fill="#FDE68A" stroke="#B45309" stroke-width="5" stroke-linejoin="round"/>'
    + pencil(8, 12, 38)
)
A["EditCredentials.png"] = svg(
    '<circle cx="44" cy="48" r="24" fill="#FBBF24" stroke="#B45309" stroke-width="5"/>'
    '<circle cx="44" cy="48" r="9" fill="#FFFFFF"/>'
    '<path d="M62 66 L104 108" stroke="#D97706" stroke-width="14" stroke-linecap="round"/>'
    '<path d="M82 86 L74 94 M94 98 L86 106" stroke="#D97706" stroke-width="10" '
    'stroke-linecap="round"/>'
    + pencil(20, 24, 42)
)
A["ConnectToServer.png"] = svg(
    '<rect x="20" y="18" width="66" height="28" rx="7" fill="url(#blue)" stroke="#1D4ED8" '
    'stroke-width="4"/>'
    '<rect x="20" y="52" width="66" height="28" rx="7" fill="url(#blue)" stroke="#1D4ED8" '
    'stroke-width="4"/>'
    '<rect x="20" y="86" width="66" height="28" rx="7" fill="url(#blue)" stroke="#1D4ED8" '
    'stroke-width="4"/>'
    '<circle cx="34" cy="32" r="4" fill="#86EFAC"/><circle cx="34" cy="66" r="4" fill="#86EFAC"/>'
    '<circle cx="34" cy="100" r="4" fill="#86EFAC"/>'
    '<path d="M90 64 H106 V94" fill="none" stroke="#334155" stroke-width="7" '
    'stroke-linecap="round" stroke-linejoin="round"/>'
    '<circle cx="106" cy="98" r="10" fill="#22C55E" stroke="#FFFFFF" stroke-width="3"/>'
)
A["ShowServerConnections.png"] = svg(
    '<rect x="18" y="20" width="52" height="26" rx="7" fill="url(#blue)" stroke="#1D4ED8" '
    'stroke-width="4"/>'
    '<rect x="18" y="52" width="52" height="26" rx="7" fill="url(#blue)" stroke="#1D4ED8" '
    'stroke-width="4"/>'
    '<path d="M70 33 H82 M70 65 H82 M82 33 V65" fill="none" stroke="#334155" stroke-width="6"/>'
    '<circle cx="96" cy="33" r="11" fill="#22C55E" stroke="#166534" stroke-width="4"/>'
    '<circle cx="96" cy="65" r="11" fill="#F59E0B" stroke="#B45309" stroke-width="4"/>'
    '<path d="M96 76 V92" stroke="#334155" stroke-width="6" stroke-linecap="round"/>'
    '<rect x="58" y="94" width="52" height="22" rx="7" fill="#E2E8F0" stroke="#475569" '
    'stroke-width="4"/>'
    '<circle cx="70" cy="105" r="4" fill="#22C55E"/>'
)
A["Email.png"] = svg(
    '<rect x="10" y="28" width="108" height="76" rx="12" fill="#DBEAFE" stroke="#2563EB" '
    'stroke-width="5"/>'
    '<path d="M14 34 L64 72 L114 34" fill="none" stroke="#2563EB" stroke-width="6" '
    'stroke-linejoin="round"/>'
    '<path d="M14 98 L48 68 M114 98 L80 68" fill="none" stroke="#60A5FA" stroke-width="5" '
    'stroke-linecap="round"/>'
)

# Script generator writes everything
ICONS = A
ICONS["arrow_up.png"] = svg(arrow(64, 66, 32, "#FFFFFF", "up"))
ICONS["arrow_down.png"] = svg(arrow(64, 62, 32, "#FFFFFF", "down"))
ICONS["arrow_right.png"] = svg(arrow(60, 64, 32, "#FFFFFF", "right"))
ICONS["more.png"] = svg(
    '<circle cx="30" cy="64" r="11" fill="#FFFFFF"/>'
    '<circle cx="64" cy="64" r="11" fill="#FFFFFF"/>'
    '<circle cx="98" cy="64" r="11" fill="#FFFFFF"/>'
)
ICONS["help.png"] = svg(
    '<circle cx="64" cy="64" r="49" fill="none" stroke="#FFFFFF" stroke-width="12"/>'
    '<path d="M44 48 Q44 28 66 28 Q88 28 88 48 Q88 62 72 70 Q64 75 64 86" fill="none" '
    'stroke="#FFFFFF" stroke-width="12" stroke-linecap="round"/>'
    '<circle cx="64" cy="104" r="7" fill="#FFFFFF"/>'
)


def main():
    os.makedirs(ACTION_OUT, exist_ok=True)
    os.makedirs(COMMON_OUT, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        for name, content in ICONS.items():
            out = os.path.join(ACTION_OUT, name)
            if name.startswith(("arrow_", "help", "more")):
                out = os.path.join(COMMON_OUT, name)
            svg_path = os.path.join(tmp, name + ".svg")
            with open(svg_path, "w", encoding="utf-8") as f:
                f.write(content)
            subprocess.run(
                ["rsvg-convert", "-w", "128", "-h", "128", "-o", out, svg_path],
                check=True,
            )
    print(f"generated {len(ICONS)} icons")


if __name__ == "__main__":
    main()
