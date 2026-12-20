import re
import unittest
from pathlib import Path

from PIL import Image

import build_ui_sprites as sprites

ROOT = Path(__file__).resolve().parents[1]


class ShapeTest(unittest.TestCase):
    def test_button_states_step_from_the_base_colour(self):
        strip = sprites.shapes()['button_tonal']
        self.assertEqual((256, 40), strip.size)
        pixel = [strip.getpixel((frame * 64 + 32, 20))[:3] for frame in range(4)]
        self.assertEqual(sprites.rgb('surface_highest'), pixel[0])
        self.assertTrue(pixel[0][0] < pixel[1][0] < pixel[2][0], 'hover then pressed add more of the content colour')
        self.assertEqual(sprites.rgb('surface_high'), pixel[3])

    def test_pill_corners_are_transparent_and_scrim_is_translucent(self):
        shapes = sprites.shapes()
        self.assertEqual(0, shapes['button_primary'].getpixel((0, 0))[3])
        self.assertEqual(255, shapes['button_primary'].getpixel((32, 20))[3])
        self.assertEqual(153, shapes['scrim'].getpixel((4, 4))[3])


class GeneratedFilesTest(unittest.TestCase):
    def test_every_texture_in_m3_gfx_exists_with_the_declared_size(self):
        text = (ROOT / 'ui' / 'interface' / 'm3.gfx').read_text(encoding='utf-8')
        entries = re.findall(r'name = "(GFX_m3_\w+)" texturefile = "([^"]+)" noOfFrames = (\d+)', text)
        self.assertGreater(len(entries), 40)
        for name, texture, frames in entries:
            path = ROOT / 'ui' / texture
            self.assertTrue(path.is_file(), f'{name}: {texture}')
            with Image.open(path) as image:
                self.assertEqual(0, image.width % int(frames), name)

    def test_every_built_icon_has_a_registered_svg_source(self):
        ledger = (ROOT / 'art' / 'licenses.tsv').read_text(encoding='utf-8')
        for name in sprites.ICONS:
            self.assertIn(f'ui/icons/{name}_24px.svg', ledger)


if __name__ == '__main__':
    unittest.main()
