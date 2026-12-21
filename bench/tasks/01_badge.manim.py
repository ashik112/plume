from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        disc = Circle(radius=150 / 50, color=ManimColor('#2b6cb0'), fill_opacity=1, stroke_width=0).move_to(px(200, 200))
        star = Star(5, outer_radius=110 / 50, inner_radius=46 / 50, start_angle=PI, color=ManimColor('#f6c445'), fill_opacity=1, stroke_width=0).move_to(px(200, 205))
        rim = Circle(radius=132 / 50, color=WHITE, stroke_width=8).move_to(px(200, 200))
        self.add(disc, star, rim)
