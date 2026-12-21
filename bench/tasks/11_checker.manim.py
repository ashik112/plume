from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        for i in range(8):
            for j in range(8):
                if (i + j) % 2 == 0:
                    square = Square(side_length=1, color=ManimColor('#264653'), fill_opacity=1, stroke_width=0)
                    square.move_to(px(50 * i, 50 * j), aligned_edge=UL)
                    self.add(square)
