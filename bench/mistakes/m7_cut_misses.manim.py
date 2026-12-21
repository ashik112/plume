from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        ring = Difference(
            Circle(radius=120 / 50).move_to(px(200, 200)),
            Circle(radius=60 / 50).move_to(px(500, 200)),
            color=ManimColor('#e63946'),
            fill_opacity=1,
            stroke_width=0,
        )
        self.add(ring)
