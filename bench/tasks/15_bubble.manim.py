from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        body = RoundedRectangle(width=300 / 50, height=180 / 50, corner_radius=30 / 50).move_to(px(200, 170))
        tail = Polygon(px(120, 250), px(110, 320), px(180, 250))
        bubble = Union(body, tail)
        bubble.set_fill(ManimColor('#f1faee'), opacity=1)
        bubble.set_stroke(ManimColor('#1d3557'), width=12)
        self.add(bubble)
