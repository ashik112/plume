from manim import *

config.background_color = ManimColor('#03045e')
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


def polar(r, degrees, center):
    angle = degrees * DEGREES
    return center[0] + r * np.cos(angle), center[1] + r * np.sin(angle)


class Task(Scene):
    def construct(self):
        for i in range(60):
            x, y = polar(14 * np.sqrt(i + 1), i * 137.5, (200, 200))
            seed = Star(5, outer_radius=9 / 50, inner_radius=4 / 50, color=ManimColor('#ffd60a'), fill_opacity=1, stroke_width=0).move_to(px(x, y))
            self.add(seed)
