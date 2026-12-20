import unittest
from pathlib import Path

import svg_path


def area(mask):
    return sum(v * c for v, c in enumerate(mask.histogram())) / 255


class PathTest(unittest.TestCase):
    def test_square_fills_its_box(self):
        mask = svg_path.coverage('M0 0H10V10H0Z', (0, 0, 10, 10), 10)
        self.assertEqual(100, area(mask))

    def test_relative_commands_and_implicit_repeats(self):
        mask = svg_path.coverage('m0 0 h10 v10 h-10 z', (0, 0, 10, 10), 10)
        self.assertEqual(100, area(mask))
        self.assertEqual([[(0, 0), (4, 0), (4, 4)]], svg_path.subpaths('M0 0 4 0 4 4'))

    def test_hole_is_subtracted(self):
        mask = svg_path.coverage('M0 0H10V10H0ZM2 2V8H8V2Z', (0, 0, 10, 10), 10)
        self.assertAlmostEqual(100 - 36, area(mask), delta=5)

    def test_arc_circle_area_with_spaced_and_compact_flags(self):
        for d in ('M0 5a5 5 0 1 0 10 0a5 5 0 1 0 -10 0Z', 'M0 5a5 5 0 1010 0a5 5 0 10-10 0Z'):
            mask = svg_path.coverage(d, (0, 0, 10, 10), 40)
            self.assertAlmostEqual(3.14159 * 25 * 16, area(mask), delta=40, msg=d)

    def test_curves_stay_in_the_box_and_bad_input_is_rejected(self):
        points = svg_path.subpaths('M0 0C0 10 10 10 10 0Q5 -5 0 0T10 0Z')[0]
        self.assertTrue(all(-6 <= x <= 11 and -6 <= y <= 11 for x, y in points))
        with self.assertRaises(ValueError):
            list(svg_path.tokens('M0 0X1'))

    def test_downloaded_material_symbol_renders_something(self):
        path = Path(__file__).resolve().parents[1] / 'ui' / 'icons' / 'science_24px.svg'
        if not path.is_file():
            self.skipTest('icon not copied yet')
        image = svg_path.icon(path.read_text(encoding='utf-8'), 48, (232, 226, 212))
        self.assertGreater(area(image.getchannel('A')), 200)
        self.assertEqual((232, 226, 212), image.getpixel((24, 40))[:3])


if __name__ == '__main__':
    unittest.main()
