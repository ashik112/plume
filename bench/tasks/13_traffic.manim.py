from manim import *

config.background_color = ManimColor('#dfe7fd')
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        pole = Rectangle(width=24 / 50, height=120 / 50, color=ManimColor('#555b6e'), fill_opacity=1, stroke_width=0).move_to(px(200, 280), aligned_edge=UP)
        box = RoundedRectangle(width=120 / 50, height=280 / 50, corner_radius=24 / 50, color=ManimColor('#22223b'), fill_opacity=1, stroke_width=0).move_to(px(200, 160))
        self.add(pole, box)
        for y, color in [(70, '#e63946'), (160, '#f4a261'), (250, '#2a9d8f')]:
            light = Circle(radius=32 / 50, color=ManimColor(color), fill_opacity=1, stroke_width=0).move_to(px(200, y))
            self.add(light)
