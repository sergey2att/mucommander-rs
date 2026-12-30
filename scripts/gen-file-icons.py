#!/usr/bin/env python3
"""Generate high-resolution file icons (128x128) into crates/mc-gui/assets/file.

The original muCommander icon set was 16x16 pixel art; this script redraws the
same 43 file-type icons as clean vector art. Run from the repo root:
  python3 scripts/gen-file-icons.py
Requires rsvg-convert (librsvg) and a sans-serif font.
"""
import math
import os
import subprocess
import tempfile

OUT = "crates/mc-gui/assets/file"
FONT = "Helvetica Neue, Helvetica, Arial, sans-serif"


def page():
    body = (
        '<path d="M24 18 Q24 8 34 8 H80 L104 32 V110 Q104 120 94 120 H34 '
        'Q24 120 24 110 Z" fill="url(#paper)" stroke="#C7D2E0" stroke-width="2"/>'
        '<path d="M80 8 L104 32 H86 Q80 32 80 26 Z" fill="#D7E1ED" stroke="#C7D2E0" stroke-width="2"/>'
    )
    defs = (
        '<linearGradient id="paper" x1="0" y1="0" x2="0" y2="1">'
        '<stop offset="0" stop-color="#FFFFFF"/><stop offset="1" stop-color="#EEF3F9"/>'
        '</linearGradient>'
    )
    return defs, body


def doc_icon(inner, defs_extra=""):
    defs, body = page()
    return svg(body + inner, defs + defs_extra)


def letter(text, color, size=64, y=92, x=62, family=FONT, weight=800, extra=""):
    return (
        f'<text x="{x}" y="{y}" font-family="{family}" font-weight="{weight}" '
        f'font-size="{size}" fill="{color}" text-anchor="middle" {extra}>{text}</text>'
    )


def svg(body, defs=""):
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" '
        f'width="128" height="128"><defs>{defs}</defs>{body}</svg>'
    )


def box_icon():
    body = (
        '<defs>'
        '<linearGradient id="boxFront" x1="0" y1="0" x2="0" y2="1">'
        '<stop offset="0" stop-color="#EBC084"/><stop offset="1" stop-color="#C98F4E"/>'
        '</linearGradient>'
        '<linearGradient id="boxTop" x1="0" y1="0" x2="1" y2="1">'
        '<stop offset="0" stop-color="#F6D7A8"/><stop offset="1" stop-color="#E2B173"/>'
        '</linearGradient>'
        '</defs>'
        '<polygon points="20,38 40,20 108,20 104,38" fill="url(#boxTop)" stroke="#B27A3E" '
        'stroke-width="2" stroke-linejoin="round"/>'
        '<rect x="18" y="38" width="88" height="74" rx="7" fill="url(#boxFront)" '
        'stroke="#B27A3E" stroke-width="2"/>'
        '<rect x="54" y="20" width="16" height="92" fill="#F4E3C6" opacity="0.9"/>'
        '<path d="M18 52 H106" stroke="#B27A3E" stroke-width="2" opacity="0.55"/>'
    )
    return svg(body, "")


ICONS = {}

ICONS["archive_supported.png"] = box_icon()

ICONS["archive_unsupported.png"] = box_icon().replace(
    "</svg>",
    '<circle cx="94" cy="94" r="24" fill="#DC2626" stroke="#FFFFFF" stroke-width="4"/>'
    '<rect x="82" y="90" width="24" height="8" rx="4" fill="#FFFFFF"/></svg>',
)

ICONS["audio.png"] = svg(
    '<defs><linearGradient id="note" x1="0" y1="0" x2="0" y2="1">'
    '<stop offset="0" stop-color="#475569"/><stop offset="1" stop-color="#1E293B"/>'
    '</linearGradient></defs>'
    '<ellipse cx="40" cy="94" rx="16" ry="11" transform="rotate(-20 40 94)" fill="url(#note)"/>'
    '<ellipse cx="92" cy="86" rx="16" ry="11" transform="rotate(-20 92 86)" fill="url(#note)"/>'
    '<rect x="50" y="36" width="6" height="56" fill="url(#note)"/>'
    '<rect x="102" y="28" width="6" height="56" fill="url(#note)"/>'
    '<path d="M50 36 L108 26 L108 46 L50 56 Z" fill="url(#note)"/>'
)

ICONS["cd_image.png"] = svg(
    '<defs><linearGradient id="cd" x1="0" y1="0" x2="1" y2="1">'
    '<stop offset="0" stop-color="#E0F2FE"/><stop offset="0.5" stop-color="#93C5FD"/>'
    '<stop offset="1" stop-color="#3B82F6"/></linearGradient>'
    '<radialGradient id="cdshine" cx="0.35" cy="0.3" r="0.7">'
    '<stop offset="0" stop-color="#FFFFFF" stop-opacity="0.9"/>'
    '<stop offset="1" stop-color="#FFFFFF" stop-opacity="0"/></radialGradient></defs>'
    '<circle cx="64" cy="64" r="52" fill="url(#cd)" stroke="#60A5FA" stroke-width="2"/>'
    '<circle cx="64" cy="64" r="52" fill="url(#cdshine)"/>'
    '<path d="M24 44 A52 52 0 0 1 92 18" fill="none" stroke="#FFFFFF" stroke-width="5" '
    'stroke-linecap="round" opacity="0.6"/>'
    '<circle cx="64" cy="64" r="19" fill="#EFF6FF" stroke="#60A5FA" stroke-width="2"/>'
    '<circle cx="64" cy="64" r="8" fill="#F8FAFC" stroke="#93C5FD" stroke-width="2"/>'
)

ICONS["certificate.png"] = doc_icon(
    '<rect x="36" y="24" width="52" height="9" rx="4" fill="#CBD5E1"/>'
    '<rect x="36" y="42" width="40" height="6" rx="3" fill="#E2E8F0"/>'
    '<circle cx="64" cy="86" r="24" fill="#FBBF24" stroke="#D97706" stroke-width="3"/>'
    '<path d="M54 104 L48 122 L64 114 L80 122 L74 104 Z" fill="#DC2626"/>'
    '<circle cx="64" cy="86" r="12" fill="#FDE68A"/>'
)

# Gear path
_pts = []
for i in range(16):
    r = 52 if i % 2 == 0 else 42
    a0 = (i * math.pi) / 8 - math.pi / 16
    a1 = ((i + 1) * math.pi) / 8 - math.pi / 16
    _pts.append((64 + r * math.cos(a0), 64 + r * math.sin(a0)))
gear = "M" + " L".join(f"{x:.1f} {y:.1f}" for x, y in _pts) + " Z"
ICONS["configuration.png"] = svg(
    f'<defs><linearGradient id="gear" x1="0" y1="0" x2="0" y2="1">'
    f'<stop offset="0" stop-color="#94A3B8"/><stop offset="1" stop-color="#475569"/>'
    f'</linearGradient></defs>'
    f'<path d="{gear}" fill="url(#gear)" stroke="#334155" stroke-width="2" '
    f'stroke-linejoin="round"/>'
    f'<circle cx="64" cy="64" r="18" fill="#F1F5F9" stroke="#334155" stroke-width="2"/>'
)

ICONS["database.png"] = svg(
    '<defs><linearGradient id="db" x1="0" y1="0" x2="1" y2="0">'
    '<stop offset="0" stop-color="#94A3B8"/><stop offset="0.5" stop-color="#64748B"/>'
    '<stop offset="1" stop-color="#475569"/></linearGradient></defs>'
    '<path d="M20 32 A44 16 0 0 1 108 32 V96 A44 16 0 0 1 20 96 Z" fill="url(#db)" '
    'stroke="#334155" stroke-width="2"/>'
    '<ellipse cx="64" cy="32" rx="44" ry="16" fill="#CBD5E1" stroke="#334155" stroke-width="2"/>'
    '<path d="M20 64 A44 16 0 0 0 108 64" fill="none" stroke="#334155" stroke-width="2" '
    'opacity="0.6"/>'
    '<path d="M20 80 A44 16 0 0 0 108 80" fill="none" stroke="#334155" stroke-width="2" '
    'opacity="0.4"/>'
)

ICONS["disconnect.png"] = svg(
    '<g fill="none" stroke="#64748B" stroke-width="11" stroke-linecap="round">'
    '<rect x="14" y="46" width="58" height="36" rx="18" transform="rotate(-30 64 64)"/>'
    '<rect x="56" y="46" width="58" height="36" rx="18" transform="rotate(30 64 64)"/>'
    '</g>'
    '<path d="M44 44 L84 84 M84 44 L44 84" stroke="#EF4444" stroke-width="10" '
    'stroke-linecap="round"/>'
    '<circle cx="64" cy="64" r="22" fill="#FFFFFF" opacity="0.0"/>'
)

ICONS["executable_osx.png"] = svg(
    '<rect x="12" y="22" width="104" height="84" rx="10" fill="#F8FAFC" stroke="#94A3B8" '
    'stroke-width="2"/>'
    '<path d="M12 32 Q12 22 22 22 H106 Q116 22 116 32 V42 H12 Z" fill="#E2E8F0"/>'
    '<circle cx="26" cy="32" r="4" fill="#EF4444"/>'
    '<circle cx="38" cy="32" r="4" fill="#F59E0B"/>'
    '<circle cx="50" cy="32" r="4" fill="#22C55E"/>'
    '<rect x="24" y="56" width="34" height="7" rx="3" fill="#3B82F6"/>'
    '<rect x="24" y="70" width="52" height="6" rx="3" fill="#94A3B8"/>'
    '<rect x="24" y="84" width="42" height="6" rx="3" fill="#CBD5E1"/>'
)

ICONS["executable_windows.png"] = svg(
    '<defs><linearGradient id="win" x1="0" y1="0" x2="0" y2="1">'
    '<stop offset="0" stop-color="#60A5FA"/><stop offset="1" stop-color="#2563EB"/>'
    '</linearGradient></defs>'
    '<rect x="12" y="22" width="104" height="84" rx="8" fill="#FFFFFF" stroke="#2563EB" '
    'stroke-width="2"/>'
    '<path d="M12 30 Q12 22 20 22 H108 Q116 22 116 30 V42 H12 Z" fill="url(#win)"/>'
    '<rect x="22" y="32" width="30" height="5" rx="2" fill="#FFFFFF" opacity="0.85"/>'
    '<rect x="24" y="56" width="34" height="7" rx="3" fill="#3B82F6"/>'
    '<rect x="24" y="70" width="52" height="6" rx="3" fill="#94A3B8"/>'
    '<rect x="24" y="84" width="40" height="6" rx="3" fill="#CBD5E1"/>'
)

ICONS["feed.png"] = svg(
    '<defs><linearGradient id="rss" x1="0" y1="0" x2="0" y2="1">'
    '<stop offset="0" stop-color="#FB923C"/><stop offset="1" stop-color="#EA580C"/>'
    '</linearGradient></defs>'
    '<rect x="14" y="14" width="100" height="100" rx="24" fill="url(#rss)"/>'
    '<circle cx="36" cy="92" r="10" fill="#FFFFFF"/>'
    '<path d="M26 62 A40 40 0 0 1 66 102" fill="none" stroke="#FFFFFF" stroke-width="12" '
    'stroke-linecap="round"/>'
    '<path d="M26 34 A68 68 0 0 1 94 102" fill="none" stroke="#FFFFFF" stroke-width="12" '
    'stroke-linecap="round"/>'
)

ICONS["file.png"] = doc_icon("")

ICONS["folder.png"] = svg(
    '<defs><linearGradient id="fold" x1="0" y1="0" x2="0" y2="1">'
    '<stop offset="0" stop-color="#FCD34D"/><stop offset="1" stop-color="#F59E0B"/>'
    '</linearGradient></defs>'
    '<path d="M14 34 Q14 26 22 26 H48 L58 38 H106 Q114 38 114 46 V100 Q114 110 104 110 '
    'H24 Q14 110 14 100 Z" fill="#D97706"/>'
    '<path d="M14 48 Q14 40 22 40 H106 Q114 40 114 48 V100 Q114 110 104 110 H24 '
    'Q14 110 14 100 Z" fill="url(#fold)" stroke="#D97706" stroke-width="2"/>'
    '<path d="M22 52 H106" stroke="#FEF3C7" stroke-width="4" stroke-linecap="round" '
    'opacity="0.7"/>'
)

ICONS["font.png"] = doc_icon(
    letter("A", "#DC2626", 66, 98, 64, "Georgia, Times New Roman, serif", 700)
)
ICONS["font_truetype.png"] = doc_icon(
    letter("T", "#2563EB", 66, 98, 64, "Georgia, Times New Roman, serif", 700)
)

ICONS["image_bitmap.png"] = doc_icon(
    '<g transform="rotate(-42 64 64)">'
    '<rect x="58" y="18" width="12" height="62" rx="6" fill="#FBBF24" stroke="#D97706" '
    'stroke-width="2"/>'
    '<rect x="55" y="74" width="18" height="12" rx="3" fill="#94A3B8"/>'
    '<path d="M55 86 H73 L68 108 Q64 116 60 108 Z" fill="#3B82F6"/>'
    '</g>'
)

ICONS["image_vector.png"] = doc_icon(
    '<path d="M40 92 C40 66 64 60 68 42 C72 26 92 40 88 58 C84 76 60 84 56 100" '
    'fill="none" stroke="#2563EB" stroke-width="7" stroke-linecap="round"/>'
    '<rect x="32" y="88" width="10" height="10" rx="2" fill="#FFFFFF" stroke="#2563EB" '
    'stroke-width="3"/>'
    '<circle cx="68" cy="42" r="7" fill="#FFFFFF" stroke="#2563EB" stroke-width="3"/>'
    '<circle cx="88" cy="58" r="7" fill="#FFFFFF" stroke="#2563EB" stroke-width="3"/>'
    '<rect x="51" y="96" width="10" height="10" rx="2" fill="#FFFFFF" stroke="#2563EB" '
    'stroke-width="3"/>'
)

ICONS["library.png"] = svg(
    '<g stroke="#1E293B" stroke-width="2">'
    '<rect x="20" y="82" width="88" height="20" rx="4" fill="#3B82F6"/>'
    '<rect x="24" y="62" width="82" height="20" rx="4" fill="#22C55E"/>'
    '<rect x="28" y="42" width="76" height="20" rx="4" fill="#F59E0B"/>'
    '<rect x="34" y="26" width="64" height="18" rx="4" fill="#EF4444"/>'
    '</g>'
    '<g fill="#FFFFFF" opacity="0.7">'
    '<rect x="30" y="26" width="6" height="18"/><rect x="30" y="42" width="6" height="20"/>'
    '<rect x="30" y="62" width="6" height="20"/><rect x="26" y="82" width="6" height="20"/>'
    '</g>'
)

ICONS["link.png"] = doc_icon(
    '<circle cx="86" cy="88" r="30" fill="#2563EB" stroke="#FFFFFF" stroke-width="4"/>'
    '<path d="M74 100 L98 76 M82 76 H98 V92" fill="none" stroke="#FFFFFF" stroke-width="7" '
    'stroke-linecap="round" stroke-linejoin="round"/>'
)

ICONS["linux.png"] = svg(
    '<ellipse cx="64" cy="70" rx="38" ry="46" fill="#1E293B"/>'
    '<ellipse cx="64" cy="79" rx="24" ry="32" fill="#F8FAFC"/>'
    '<circle cx="64" cy="40" r="26" fill="#1E293B"/>'
    '<ellipse cx="53" cy="36" rx="8" ry="10" fill="#FFFFFF"/>'
    '<ellipse cx="75" cy="36" rx="8" ry="10" fill="#FFFFFF"/>'
    '<circle cx="54" cy="37" r="4" fill="#0F172A"/>'
    '<circle cx="74" cy="37" r="4" fill="#0F172A"/>'
    '<path d="M54 48 Q64 42 74 48 L64 58 Z" fill="#F59E0B"/>'
    '<ellipse cx="44" cy="112" rx="16" ry="9" fill="#F59E0B"/>'
    '<ellipse cx="84" cy="112" rx="16" ry="9" fill="#F59E0B"/>'
)

ICONS["macromedia_actionscript.png"] = doc_icon(
    letter("AS", "#DC2626", 48, 90, 62, FONT, 800, 'font-style="italic"')
)
ICONS["macromedia_flash.png"] = doc_icon(
    letter("fl", "#DC2626", 64, 92, 64, FONT, 800, 'font-style="italic"')
)
ICONS["macromedia_freehand.png"] = doc_icon(
    letter("fh", "#14B8A6", 64, 92, 64, FONT, 800, 'font-style="italic"')
)


def office_letter(symbol, c1, c2):
    return svg(
        f'<defs><linearGradient id="off" x1="0" y1="0" x2="0" y2="1">'
        f'<stop offset="0" stop-color="{c1}"/><stop offset="1" stop-color="{c2}"/>'
        f'</linearGradient></defs>'
        f'<rect x="18" y="18" width="92" height="92" rx="18" fill="url(#off)"/>'
        + letter(symbol, "#FFFFFF", 68, 96, 64, FONT, 800)
    )


ICONS["ms_excel.png"] = office_letter("X", "#22C55E", "#15803D")
ICONS["ms_powerpoint.png"] = office_letter("P", "#FB923C", "#EA580C")
ICONS["ms_word.png"] = office_letter("W", "#60A5FA", "#1D4ED8")

ICONS["ms_visualstudio.png"] = svg(
    '<defs><linearGradient id="vs" x1="0" y1="0" x2="1" y2="1">'
    '<stop offset="0" stop-color="#A78BFA"/><stop offset="1" stop-color="#6D28D9"/>'
    '</linearGradient></defs>'
    '<path d="M18 40 L64 64 L18 88 Z" fill="url(#vs)"/>'
    '<path d="M110 40 L64 64 L110 88 Z" fill="url(#vs)"/>'
    '<path d="M52 28 L76 100 L92 100 L68 28 Z" fill="url(#vs)"/>'
)

ICONS["ms_windows_shortcut.png"] = doc_icon(
    '<rect x="54" y="54" width="52" height="52" rx="14" fill="#2563EB" stroke="#FFFFFF" '
    'stroke-width="4"/>'
    '<path d="M70 96 L92 74 M78 74 H92 V88" fill="none" stroke="#FFFFFF" stroke-width="7" '
    'stroke-linecap="round" stroke-linejoin="round"/>'
)

ICONS["network.png"] = svg(
    '<defs><linearGradient id="chain" x1="0" y1="0" x2="1" y2="1">'
    '<stop offset="0" stop-color="#94A3B8"/><stop offset="1" stop-color="#475569"/>'
    '</linearGradient></defs>'
    '<g fill="none" stroke="url(#chain)" stroke-width="13" stroke-linecap="round">'
    '<rect x="16" y="44" width="56" height="36" rx="18" transform="rotate(-30 64 64)"/>'
    '<rect x="56" y="44" width="56" height="36" rx="18" transform="rotate(30 64 64)"/>'
    '</g>'
)

ICONS["pdf.png"] = doc_icon(
    '<rect x="28" y="48" width="72" height="48" rx="10" fill="#DC2626"/>'
    + letter("PDF", "#FFFFFF", 28, 82, 64, FONT, 800)
)

ICONS["source.png"] = doc_icon(letter("S", "#2563EB", 68, 98, 62))
ICONS["source_c.png"] = doc_icon(letter("C", "#2563EB", 68, 98, 64))
ICONS["source_c_header.png"] = doc_icon(letter("h", "#2563EB", 70, 98, 64))
ICONS["source_cplusplus.png"] = doc_icon(
    letter("C", "#2563EB", 58, 96, 50) + letter("++", "#2563EB", 34, 84, 86)
)
ICONS["source_csharp.png"] = doc_icon(
    letter("C", "#2563EB", 58, 96, 50) + letter("#", "#2563EB", 36, 84, 86)
)

ICONS["source_java.png"] = svg(
    '<g fill="none" stroke="#2563EB" stroke-width="6" stroke-linecap="round">'
    '<path d="M48 34 Q42 24 50 16"/><path d="M64 34 Q58 22 66 12"/>'
    '<path d="M80 34 Q74 24 82 16"/></g>'
    '<path d="M26 50 H98 V78 Q98 106 64 106 Q30 106 30 78 Z" fill="#FFFFFF" '
    'stroke="#1D4ED8" stroke-width="4"/>'
    '<path d="M22 52 Q64 40 106 52" fill="none" stroke="#F97316" stroke-width="5" '
    'stroke-linecap="round"/>'
    '<path d="M98 60 Q118 62 112 82 Q108 94 94 90" fill="none" stroke="#1D4ED8" '
    'stroke-width="6" stroke-linecap="round"/>'
    '<ellipse cx="64" cy="114" rx="42" ry="7" fill="#1D4ED8" opacity="0.35"/>'
)

ICONS["source_php.png"] = svg(
    '<defs><linearGradient id="php" x1="0" y1="0" x2="0" y2="1">'
    '<stop offset="0" stop-color="#818CF8"/><stop offset="1" stop-color="#4F46E5"/>'
    '</linearGradient></defs>'
    '<ellipse cx="64" cy="64" rx="54" ry="34" fill="url(#php)" stroke="#3730A3" '
    'stroke-width="2"/>'
    + letter("php", "#FFFFFF", 44, 78, 64, FONT, 800, 'font-style="italic"')
)

ICONS["source_ruby.png"] = svg(
    '<polygon points="64,12 108,44 92,112 36,112 20,44" fill="#DC2626" stroke="#991B1B" '
    'stroke-width="2" stroke-linejoin="round"/>'
    '<polygon points="64,12 86,44 64,52 42,44" fill="#F87171"/>'
    '<polygon points="20,44 42,44 36,112" fill="#EF4444"/>'
    '<polygon points="108,44 86,44 92,112" fill="#B91C1C"/>'
    '<polygon points="42,44 86,44 92,112 36,112" fill="#F43F5E"/>'
    '<polygon points="64,52 86,44 92,112 36,112 42,44" fill="#E11D48" opacity="0.7"/>'
)

ICONS["source_web.png"] = svg(
    '<defs><radialGradient id="globe" cx="0.4" cy="0.35" r="0.75">'
    '<stop offset="0" stop-color="#7DD3FC"/><stop offset="1" stop-color="#1D4ED8"/>'
    '</radialGradient></defs>'
    '<circle cx="64" cy="64" r="52" fill="url(#globe)" stroke="#1E40AF" stroke-width="2"/>'
    '<path d="M22 50 Q44 40 54 56 Q58 72 42 76 Q24 78 22 50 Z" fill="#22C55E" opacity="0.9"/>'
    '<path d="M74 30 Q98 38 104 62 Q88 64 82 50 Q76 40 74 30 Z" fill="#22C55E" opacity="0.9"/>'
    '<path d="M70 82 Q94 80 96 94 Q78 110 62 108 Q66 92 70 82 Z" fill="#16A34A" opacity="0.9"/>'
    '<ellipse cx="64" cy="64" rx="26" ry="52" fill="none" stroke="#FFFFFF" stroke-width="3" '
    'opacity="0.6"/>'
    '<path d="M16 64 H112" stroke="#FFFFFF" stroke-width="3" opacity="0.6"/>'
)

ICONS["source_xml.png"] = doc_icon(
    letter("&lt;/&gt;", "#EA580C", 34, 82, 64, FONT, 800)
)

ICONS["text.png"] = doc_icon(
    '<rect x="36" y="30" width="42" height="7" rx="3" fill="#94A3B8"/>'
    '<rect x="36" y="46" width="52" height="6" rx="3" fill="#CBD5E1"/>'
    '<rect x="36" y="60" width="44" height="6" rx="3" fill="#CBD5E1"/>'
    '<rect x="36" y="74" width="34" height="6" rx="3" fill="#CBD5E1"/>'
    '<g transform="rotate(38 78 84)">'
    '<rect x="72" y="34" width="12" height="60" rx="5" fill="#FBBF24" stroke="#D97706" '
    'stroke-width="2"/>'
    '<path d="M72 94 H84 L78 112 Z" fill="#FCD34D" stroke="#D97706" stroke-width="2"/>'
    '<path d="M78 104 L78 112" stroke="#1E293B" stroke-width="3"/>'
    '</g>'
)

ICONS["vcard.png"] = svg(
    '<defs><linearGradient id="card" x1="0" y1="0" x2="0" y2="1">'
    '<stop offset="0" stop-color="#60A5FA"/><stop offset="1" stop-color="#1D4ED8"/>'
    '</linearGradient></defs>'
    '<rect x="14" y="22" width="100" height="84" rx="14" fill="url(#card)" '
    'stroke="#1E40AF" stroke-width="2"/>'
    '<circle cx="44" cy="56" r="14" fill="#FFFFFF"/>'
    '<path d="M26 92 Q26 72 44 72 Q62 72 62 92 Z" fill="#FFFFFF"/>'
    '<rect x="72" y="44" width="32" height="7" rx="3" fill="#FFFFFF" opacity="0.85"/>'
    '<rect x="72" y="60" width="24" height="6" rx="3" fill="#FFFFFF" opacity="0.65"/>'
    '<rect x="72" y="76" width="28" height="6" rx="3" fill="#FFFFFF" opacity="0.65"/>'
)

ICONS["video.png"] = svg(
    '<defs><linearGradient id="vid" x1="0" y1="0" x2="0" y2="1">'
    '<stop offset="0" stop-color="#60A5FA"/><stop offset="1" stop-color="#1D4ED8"/>'
    '</linearGradient></defs>'
    '<circle cx="64" cy="64" r="52" fill="url(#vid)" stroke="#FFFFFF" stroke-width="5"/>'
    '<polygon points="52,40 92,64 52,88" fill="#FFFFFF"/>'
)


def main():
    os.makedirs(OUT, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        for name, content in ICONS.items():
            svg_path = os.path.join(tmp, name + ".svg")
            with open(svg_path, "w", encoding="utf-8") as f:
                f.write(content)
            subprocess.run(
                [
                    "rsvg-convert",
                    "-w",
                    "128",
                    "-h",
                    "128",
                    "-o",
                    os.path.join(OUT, name),
                    svg_path,
                ],
                check=True,
            )
    print(f"generated {len(ICONS)} icons in {OUT}")


if __name__ == "__main__":
    main()
