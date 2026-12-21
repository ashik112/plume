from manim import *

config.background_color = ManimColor('#1b1b3a')
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        panel = RoundedRectangle(width=320 / 50, height=120 / 50, corner_radius=12 / 50, color=ManimColor('#e94560'), fill_opacity=1, stroke_width=0).move_to(px(200, 260))
        title = Text("PLUME", font="Arial", font_size=108, color=WHITE).move_to(px(200, 130))
        sub = Text("2D for agents", font="Arial", font_size=54, color=WHITE).move_to(px(200, 260))
        self.add(panel, title, sub)
