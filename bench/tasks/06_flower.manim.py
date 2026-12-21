from manim import *

config.background_color = ManimColor('#e8f6ef')
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        for i in range(8):
            petal = Ellipse(width=68 / 50, height=160 / 50, color=ManimColor('#ff6f91'), fill_opacity=1, stroke_width=0).move_to(px(200, 115))
            petal.rotate(i * TAU / 8, about_point=px(200, 200))
            self.add(petal)
        center = Circle(radius=45 / 50, color=ManimColor('#ffc75f'), fill_opacity=1, stroke_width=0).move_to(px(200, 200))
        self.add(center)
