from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        circle = Circle(radius=140 / 50, color=ManimColor('#e76f51'), stroke_width=12, cap_style=CapStyleType.SQUARE).move_to(px(200, 200))
        circle_d = DashedVMobject(circle, num_dashes=29, dashed_ratio=0.6)
        cross_h = DashedLine(px(80, 200), px(320, 200), dash_length=10 / 50, color=ManimColor('#264653'), stroke_width=8, cap_style=CapStyleType.SQUARE)
        cross_v = DashedLine(px(200, 80), px(200, 320), dash_length=10 / 50, color=ManimColor('#264653'), stroke_width=8, cap_style=CapStyleType.SQUARE)
        self.add(circle_d, cross_h, cross_v)
