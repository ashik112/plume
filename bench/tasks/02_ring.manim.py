from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        ring = Annulus(inner_radius=90 / 50, outer_radius=150 / 50, color=ManimColor('#e4572e'), fill_opacity=1, stroke_width=0).move_to(px(200, 200))
        dot = Circle(radius=40 / 50, color=ManimColor('#29335c'), fill_opacity=1, stroke_width=0).move_to(px(200, 200))
        self.add(ring, dot)
