from manim import *

config.background_color = ManimColor('#f2e8cf')
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        plate = RoundedRectangle(width=240 / 50, height=320 / 50, corner_radius=30 / 50).move_to(px(200, 200))
        circle = Circle(radius=40 / 50).move_to(px(200, 165))
        slot = Polygon(px(180, 180), px(220, 180), px(240, 290), px(160, 290))
        keyhole = Difference(Difference(plate, circle), slot, color=ManimColor('#bc6c25'), fill_opacity=1, stroke_width=0)
        self.add(keyhole)
