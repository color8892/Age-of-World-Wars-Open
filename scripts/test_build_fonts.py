import tempfile
import unittest
from pathlib import Path

from PIL import Image

import build_fonts

FONT = Path(r'C:\Windows\Fonts\NotoSansTC-VF.ttf')


class CharsetTest(unittest.TestCase):
    def test_collects_ascii_and_text_characters_without_controls(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / 'l_chinese.yml'
            path.write_text('\ufeffkey: "戰略\t"\n', encoding='utf-8')
            chars = build_fonts.charset([Path(root)])
        self.assertIn('A', chars)
        self.assertIn('戰', chars)
        self.assertNotIn('\t', chars)
        self.assertNotIn('\ufeff', chars)


class InterfaceTest(unittest.TestCase):
    def test_reads_literals_but_not_comments_or_lifetimes(self):
        source = r'''
// 註解 "甲"
/* 區塊 "乙" */
fn f<'a>(x: &'a str) { g('"', "丙\"丁\n", r#"戊"己"#, '庚', "\u{8f9b}"); } // 壬
'''
        self.assertEqual(set('"丙丁戊己庚辛'), build_fonts.rust_literals(source))

    def test_check_names_the_size_and_character_without_a_glyph(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for folder in ('src', 'crates/a/tests', 'content/own/localisation', 'ui/fonts'):
                (root / folder).mkdir(parents=True)
            (root / 'src/panel.rs').write_text('draw("損壞");', encoding='utf-8')
            (root / 'src/panel_unit_tests.rs').write_text('draw("測");', encoding='utf-8')
            (root / 'crates/a/tests/t.rs').write_text('draw("試");', encoding='utf-8')
            full = [*range(32, 127), ord('損'), ord('壞')]
            for size in build_fonts.SIZES:
                ids = [c for c in full if not (size == 22 and c == ord('壞'))]
                (root / f'ui/fonts/ui_sans_tc_{size}.fnt').write_text(
                    ''.join(f'char id={c} x=0\n' for c in ids), encoding='utf-8')
            errors = build_fonts.check_committed(root)
        self.assertEqual(1, len(errors), errors)
        self.assertIn('22 px fonts lack 1 interface characters: 壞 (U+58DE)', errors[0])

    def test_committed_fonts_draw_all_interface_text(self):
        self.assertEqual([], build_fonts.check_committed(build_fonts.ROOT))


@unittest.skipUnless(FONT.is_file(), 'Noto Sans TC is not installed')
class BuildTest(unittest.TestCase):
    def test_writes_parseable_bmfont_with_drawn_glyphs_and_reports_missing(self):
        with tempfile.TemporaryDirectory() as root:
            out = Path(root)
            result = build_fonts.build(FONT, 16, [' ', 'A', '戰', '\U000F0000'], out, 'test', 'Regular')
            self.assertEqual(['\U000F0000'], result['missing'])
            lines = (out / 'test.fnt').read_text(encoding='utf-8').splitlines()
            self.assertTrue(lines[1].startswith('common lineHeight='))
            self.assertIn('page id=0 file="test_0.png"', lines)
            chars = {}
            for line in lines:
                if line.startswith('char '):
                    fields = dict(part.split('=') for part in line.split()[1:])
                    chars[int(fields['id'])] = {key: int(value) for key, value in fields.items()}
            self.assertEqual({32, 65, 0x6230}, set(chars))
            glyph = chars[0x6230]
            with Image.open(out / 'test_0.png') as page:
                box = (glyph['x'], glyph['y'], glyph['x'] + glyph['width'], glyph['y'] + glyph['height'])
                self.assertIsNotNone(page.crop(box).getchannel('A').getbbox())

    def test_rebuild_keeps_existing_glyphs_the_font_cannot_draw(self):
        with tempfile.TemporaryDirectory() as root:
            out = Path(root)
            Image.new('RGBA', (8, 8), (255, 255, 255, 77)).save(out / 'test_0.png')
            (out / 'test.fnt').write_text(
                'page id=0 file="test_0.png"\n'
                'char id=983040 x=2 y=3 width=4 height=5 xoffset=-1 yoffset=6 xadvance=9 page=0\n', encoding='utf-8')
            kept = build_fonts.existing_glyphs(out / 'test.fnt')
            result = build_fonts.build(FONT, 16, ['戰', '\U000F0000'], out, 'test', 'Regular', kept)
            self.assertEqual([], result['missing'])
            again = build_fonts.existing_glyphs(out / 'test.fnt')
            self.assertEqual({'戰', '\U000F0000'}, set(again))
            before, after = kept['\U000F0000'], again['\U000F0000']
            self.assertEqual(before[1:], after[1:])
            self.assertEqual(before.bitmap.tobytes(), after.bitmap.tobytes())


if __name__ == '__main__':
    unittest.main()
