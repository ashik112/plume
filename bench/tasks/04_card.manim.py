from manim import *

config.background_color = ManimColor('#eef1f5')
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


def rounded(width, height, radius, color, opacity=1):
    return RoundedRectangle(width=width / 50, height=height / 50, corner_radius=radius / 50, color=color, fill_opacity=opacity, stroke_width=0)


class Task(Scene):
    def construct(self):
        for grow in range(-12, 17, 2):
            shadow = rounded(300 + 2 * grow, 200 + 2 * grow, 18 + grow, BLACK, opacity=0.02).move_to(px(200, 208))
            self.add(shadow)
        card = rounded(300, 200, 18, WHITE).move_to(px(200, 200))
        avatar = Circle(radius=36 / 50, color=ManimColor('#7c9eb2'), fill_opacity=1, stroke_width=0).move_to(px(110, 160))
        line1 = rounded(170, 18, 9, ManimColor('#3a4750')).move_to(px(165, 148), aligned_edge=LEFT)
        line2 = rounded(120, 14, 7, ManimColor('#9aa5ad')).move_to(px(165, 178), aligned_edge=LEFT)
        button = rounded(240, 44, 22, ManimColor('#3a86ff')).move_to(px(200, 255))
        self.add(card, avatar, line1, line2, button)
