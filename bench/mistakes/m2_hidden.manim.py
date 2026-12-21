from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        badge = Circle(radius=30 / 50, color=ManimColor('#e63946'), fill_opacity=1, stroke_width=0).move_to(px(200, 200))
        card = Rectangle(width=300 / 50, height=300 / 50, color=ManimColor('#457b9d'), fill_opacity=1, stroke_width=0).move_to(px(200, 200))
        self.add(badge, card)
