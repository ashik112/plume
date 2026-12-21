from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        dots = VGroup(*[
            Circle(radius=11 / 50, color=ManimColor('#2a9d8f'), fill_opacity=1, stroke_width=0).move_to(px(32 + 30 * i, 32 + 30 * j))
            for i in range(12)
            for j in range(12)
        ])
        self.add(dots)
