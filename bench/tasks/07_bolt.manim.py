from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        tile = RoundedRectangle(width=300 / 50, height=300 / 50, corner_radius=64 / 50, stroke_width=0).move_to(px(200, 200))
        tile.set_fill([ManimColor('#7b2ff7'), ManimColor('#f107a3')], opacity=1)
        tile.set_sheen_direction(DR)
        points = [(220, 70), (120, 220), (190, 220), (170, 330), (280, 170), (210, 170), (240, 70)]
        bolt = Polygon(*[px(x, y) for x, y in points], color=WHITE, fill_opacity=1, stroke_width=0)
        self.add(tile, bolt)
