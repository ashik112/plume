from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        mark = Exclusion(
            Circle(radius=100 / 50).move_to(px(160, 200)),
            Circle(radius=100 / 50).move_to(px(240, 200)),
            color=ManimColor('#3a0ca3'),
            fill_opacity=1,
            stroke_width=0,
        )
        self.add(mark)
