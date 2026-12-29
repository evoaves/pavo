# Mutations

Deliberate mistakes in the SDK, and the tests that catch them. A test that stays green while the SDK is wrong proves
nothing, so each mistake names the tests that must fail, before the run. Some tests start a process of their own; the
mutants T1 to T5 are mistakes in the helper that watches it.

The kit is [`tools/mutations/run.py`](../tools/mutations/run.py); its documentation defines the verdicts. KILLED means
that the named test failed at one of its own assertions. A mutant that does not compile, or a panic anywhere else, does
not count. When a patch does not match the source any more, every run that the mutant predicts counts as failed. The kit
runs on Linux, in the directory `sdk` of a copy of the repository without `.git`:

```sh
python3 tools/mutations/run.py > mutations.log; rc=$?; cat mutations.log; exit $rc
```

CI runs only the tests of the kit, not the mutants. Run it again after a change of the constructors, of `ElementExt`, of `src/app/`, of the examples or
of their tests, and replace the table with the output of `python3 tools/mutations/run.py --report mutations.log`.

## Results

135 mutants, 244 of 244 predicted runs KILLED, on a development state before 1.0.0. The last column is the assertion that failed,
under `crates/pavo-sdk/tests/` unless the path starts with `crates/`. A test that starts with `lib::` is a unit test of the
library.

The kit was not run again for 1.0.0: pavo-ui and some test files changed since that run, so the line numbers may be off.
The unit tests in `src/app/tests.rs` have moved since then too, into the modules under `src/app/tests/`. The table keeps
their old names; `run.py` has the new ones.

| Mutant | What is wrong | Test | Verdict | Where |
|---|---|---|---|---|
| C1 | `column` builds a row | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C1 | `column` builds a row | `equivalence::constructors::empty_constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C1 | `column` builds a row | `equivalence::arguments::no_children_in_any_form_match_upstream` | KILLED | equivalence/support.rs:155 |
| C1 | `column` builds a row | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C2 | `column` adds a gap | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C2 | `column` adds a gap | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C3 | `row` reverses its children | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C3 | `row` reverses its children | `equivalence::arguments::children_in_any_form_match_upstream` | KILLED | equivalence/support.rs:155 |
| C3 | `row` reverses its children | `equivalence::arguments::nested_arrays_match_upstream` | KILLED | equivalence/support.rs:159 |
| C3 | `row` reverses its children | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C4 | `stack` builds a panel | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C4 | `stack` builds a panel | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C5 | `panel` loses its default padding | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C5 | `panel` loses its default padding | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C6 | `label` sets a text role | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C6 | `label` sets a text role | `equivalence::arguments::text_in_any_form_matches_upstream` | KILLED | equivalence/support.rs:155 |
| C6 | `label` sets a text role | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C7 | `button` is disabled | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:159 |
| C7 | `button` is disabled | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:159 |
| C8 | `input` changes the value | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:159 |
| C8 | `input` changes the value | `equivalence::constructors::interactive_constructors_deliver_the_same_messages` | KILLED | equivalence/support.rs:159 |
| C9 | `input` changes the text of its message | `equivalence::constructors::interactive_constructors_deliver_the_same_messages` | KILLED | equivalence/constructors.rs:211 |
| C10 | `textarea` is one row lower | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C10 | `textarea` is one row lower | `equivalence::constructors::empty_constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C11 | a constructor without an equivalence case | `equivalence::constructors::every_constructor_has_a_case` | KILLED | equivalence/constructors.rs:106 |
| C12 | `column` exchanges its first two children | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C12 | `column` exchanges its first two children | `equivalence::arguments::children_in_any_form_match_upstream` | KILLED | equivalence/support.rs:155 |
| C12 | `column` exchanges its first two children | `equivalence::arguments::nested_arrays_match_upstream` | KILLED | equivalence/support.rs:155 |
| C12 | `column` exchanges its first two children | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C13 | `stack` reverses its children | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C13 | `stack` reverses its children | `equivalence::arguments::children_in_any_form_match_upstream` | KILLED | equivalence/support.rs:155 |
| C13 | `stack` reverses its children | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C14 | `row` drops its first child | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C14 | `row` drops its first child | `equivalence::arguments::children_in_any_form_match_upstream` | KILLED | equivalence/support.rs:155 |
| C14 | `row` drops its first child | `equivalence::arguments::one_child_in_any_form_matches_upstream` | KILLED | equivalence/support.rs:155 |
| C14 | `row` drops its first child | `equivalence::arguments::nested_arrays_match_upstream` | KILLED | equivalence/support.rs:155 |
| C14 | `row` drops its first child | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C15 | `panel` drops its last child | `equivalence::constructors::constructors_match_upstream` | KILLED | equivalence/support.rs:155 |
| C15 | `panel` drops its last child | `equivalence::arguments::children_in_any_form_match_upstream` | KILLED | equivalence/support.rs:155 |
| C15 | `panel` drops its last child | `equivalence::arguments::one_child_in_any_form_matches_upstream` | KILLED | equivalence/support.rs:155 |
| C15 | `panel` drops its last child | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| C16 | `column` takes the lower size hint of an iterator for its length | `equivalence::arguments::children_in_any_form_match_upstream` | KILLED | equivalence/support.rs:155 |
| S1 | `screen` puts the key on the outer element | `screen::screen_keeps_the_focus_and_the_scroll_position_apart` | KILLED | screen.rs:122 |
| S1 | `screen` puts the key on the outer element | `screen::screen_keeps_the_caret_apart` | KILLED | screen.rs:165 |
| S1 | `screen` puts the key on the outer element | `screen::the_path_to_a_widget_goes_through_the_key_of_its_screen` | KILLED | screen.rs:187 |
| S1 | `screen` puts the key on the outer element | `equivalence::constructors::screen_matches_upstream` | KILLED | equivalence/support.rs:155 |
| S2 | `screen` does not fill the content | `screen::the_content_has_the_rectangles_that_it_has_without_screen` | KILLED | screen.rs:258 |
| S2 | `screen` does not fill the content | `screen::the_limits_of_the_content_still_count` | KILLED | screen.rs:280 |
| S2 | `screen` does not fill the content | `equivalence::constructors::screen_matches_upstream` | KILLED | equivalence/support.rs:155 |
| S3 | `screen` does not fill its container | `screen::the_content_has_the_rectangles_that_it_has_without_screen` | KILLED | screen.rs:265 |
| S3 | `screen` does not fill its container | `screen::the_limits_of_the_content_still_count` | KILLED | screen.rs:283 |
| S3 | `screen` does not fill its container | `equivalence::constructors::screen_matches_upstream` | KILLED | equivalence/support.rs:178 |
| S4 | `screen` ignores the key | `screen::screen_keeps_the_focus_and_the_scroll_position_apart` | KILLED | screen.rs:122 |
| S4 | `screen` ignores the key | `screen::screen_keeps_the_caret_apart` | KILLED | screen.rs:165 |
| S4 | `screen` ignores the key | `screen::the_path_to_a_widget_goes_through_the_key_of_its_screen` | KILLED | screen.rs:187 |
| S4 | `screen` ignores the key | `equivalence::constructors::screen_matches_upstream` | KILLED | equivalence/support.rs:155 |
| S5 | `screen` puts the key on the content and adds no element | `screen::screen_keeps_the_focus_and_the_scroll_position_apart` | KILLED | screen.rs:122 |
| S5 | `screen` puts the key on the content and adds no element | `screen::screen_keeps_the_caret_apart` | KILLED | screen.rs:165 |
| S5 | `screen` puts the key on the content and adds no element | `screen::the_path_to_a_widget_goes_through_the_key_of_its_screen` | KILLED | screen.rs:187 |
| S5 | `screen` puts the key on the content and adds no element | `screen::the_content_has_the_rectangles_that_it_has_without_screen` | KILLED | screen.rs:258 |
| S5 | `screen` puts the key on the content and adds no element | `equivalence::constructors::screen_matches_upstream` | KILLED | equivalence/support.rs:155 |
| S6 | `screen` keeps the own key of the content | `equivalence::constructors::screen_matches_upstream` | KILLED | equivalence/support.rs:155 |
| F1 | `size` exchanges width and height | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:155 |
| F1 | `size` exchanges width and height | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F2 | `size` sets a minimum instead of the height | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:155 |
| F2 | `size` sets a minimum instead of the height | `equivalence::builders::methods_for_different_properties_commute` | KILLED | equivalence/support.rs:155 |
| F2 | `size` sets a minimum instead of the height | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F3 | `fill_width` sets the height | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:155 |
| F3 | `fill_width` sets the height | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F4 | `fill_height` has another weight | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F4 | `fill_height` has another weight | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:178 |
| F5 | `padding_xy` exchanges x and y | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:155 |
| F5 | `padding_xy` exchanges x and y | `equivalence::builders::methods_for_different_properties_commute` | KILLED | equivalence/support.rs:155 |
| F5 | `padding_xy` exchanges x and y | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F6 | `padding_xy(0, 0)` keeps the default padding | `equivalence::builders::zero_padding_xy_replaces_the_default_padding` | KILLED | equivalence/support.rs:155 |
| F7 | `align_center` aligns to the end | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:155 |
| F7 | `align_center` aligns to the end | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F8 | `align_center` works on the other axis | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:155 |
| F8 | `align_center` works on the other axis | `equivalence::builders::methods_for_different_properties_commute` | KILLED | equivalence/support.rs:155 |
| F9 | `justify_center` also aligns | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:155 |
| F9 | `justify_center` also aligns | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F10 | `justify_between` centres | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:155 |
| F10 | `justify_between` centres | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F11 | `headline` sets the title role | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F11 | `headline` sets the title role | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F12 | `title` sets the headline role | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F12 | `title` sets the headline role | `equivalence::builders::methods_for_different_properties_commute` | KILLED | equivalence/support.rs:178 |
| F13 | `body` does nothing | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F13 | `body` does nothing | `equivalence::builders::methods_show_exactly_where_the_documentation_says` | KILLED | equivalence/builders.rs:230 |
| F13 | `body` does nothing | `equivalence::builders::the_last_call_for_a_property_wins` | KILLED | equivalence/support.rs:178 |
| F13 | `body` does nothing | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F14 | `caption` sets the body role | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F14 | `caption` sets the body role | `equivalence::builders::methods_show_exactly_where_the_documentation_says` | KILLED | equivalence/builders.rs:230 |
| F15 | `mono` sets the caption role | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F15 | `mono` sets the caption role | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:155 |
| F16 | `primary` sets the danger tone | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F16 | `primary` sets the danger tone | `equivalence::random::random_trees_match_upstream` | KILLED | equivalence/support.rs:159 |
| F17 | `secondary` does nothing | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F17 | `secondary` does nothing | `equivalence::builders::methods_show_exactly_where_the_documentation_says` | KILLED | equivalence/builders.rs:230 |
| F17 | `secondary` does nothing | `equivalence::builders::the_last_call_for_a_property_wins` | KILLED | equivalence/support.rs:178 |
| F18 | `danger` sets the primary tone | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F18 | `danger` sets the primary tone | `equivalence::builders::methods_for_different_properties_commute` | KILLED | equivalence/support.rs:178 |
| F19 | `ghost` sets the secondary tone | `equivalence::builders::methods_match_upstream` | KILLED | equivalence/support.rs:178 |
| F19 | `ghost` sets the secondary tone | `equivalence::builders::methods_show_exactly_where_the_documentation_says` | KILLED | equivalence/builders.rs:230 |
| F20 | a method without an equivalence case | `equivalence::builders::every_method_has_a_case` | KILLED | equivalence/builders.rs:199 |
| P1 | the prelude exports a name nobody reviewed | `prelude::every_prelude_name_is_the_item_it_stands_for` | KILLED | prelude.rs:134 |
| P2 | a group of the prelude has no reason | `prelude::every_group_of_the_prelude_states_its_reason` | KILLED | prelude.rs:45 |
| E1 | the increment button of the counter counts down | `examples::the_counter_counts` | KILLED | examples.rs:122 |
| E2 | the form does not notice a changed name | `examples::the_form_takes_text_and_saves` | KILLED | examples.rs:139 |
| E2 | the form does not notice a changed name | `examples::the_form_asks_before_it_drops_changes` | KILLED | examples.rs:167 |
| E2 | the form does not notice a changed name | `lib::app::tests::the_form_example_saves_with_ctrl_s_and_asks_when_the_window_closes` | KILLED | crates/pavo-sdk/src/app/tests.rs:2014 |
| E2 | the form does not notice a changed name | `lib::app::tests::the_examples_run_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2683 |
| E3 | the form closes although it has changes | `examples::the_form_asks_before_it_drops_changes` | KILLED | examples.rs:171 |
| E3 | the form closes although it has changes | `lib::app::tests::the_form_example_saves_with_ctrl_s_and_asks_when_the_window_closes` | KILLED | crates/pavo-sdk/src/app/tests.rs:2021 |
| E3 | the form closes although it has changes | `lib::app::tests::the_examples_run_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2683 |
| E4 | the form does not close when its changes are discarded | `examples::the_form_asks_before_it_drops_changes` | KILLED | examples.rs:195 |
| E5 | saving leaves the question of the form open | `examples::the_form_asks_before_it_drops_changes` | KILLED | examples.rs:186 |
| E5 | saving leaves the question of the form open | `lib::app::tests::the_form_example_saves_with_ctrl_s_and_asks_when_the_window_closes` | KILLED | crates/pavo-sdk/src/app/tests.rs:2024 |
| E5 | saving leaves the question of the form open | `lib::app::tests::the_examples_run_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2683 |
| E6 | the form has no Ctrl+S | `lib::app::tests::the_form_example_saves_with_ctrl_s_and_asks_when_the_window_closes` | KILLED | crates/pavo-sdk/src/app/tests.rs:2016 |
| E6 | the form has no Ctrl+S | `lib::app::tests::the_examples_run_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2683 |
| E7 | the form gets no message when the window closes | `lib::app::tests::the_form_example_saves_with_ctrl_s_and_asks_when_the_window_closes` | KILLED | crates/pavo-sdk/src/app/tests.rs:2021 |
| E7 | the form gets no message when the window closes | `lib::app::tests::the_examples_run_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2683 |
| E8 | the title of the form shows no changes | `lib::app::tests::the_form_example_saves_with_ctrl_s_and_asks_when_the_window_closes` | KILLED | crates/pavo-sdk/src/app/tests.rs:2014 |
| E9 | the screens example does without `screen` | `examples::the_screens_are_reached_and_keep_their_focus_apart` | KILLED | examples.rs:212 |
| E10 | the shortcut of the settings shows the home screen | `lib::app::tests::the_screens_example_has_a_shortcut_for_each_screen_and_for_the_theme` | KILLED | crates/pavo-sdk/src/app/tests.rs:2184 |
| E10 | the shortcut of the settings shows the home screen | `lib::app::tests::the_examples_run_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2693 |
| E11 | the screens example ignores its theme | `examples::the_screens_change_their_theme` | KILLED | examples.rs:253 |
| E11 | the screens example ignores its theme | `lib::app::tests::the_examples_run_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2693 |
| E12 | the form does not notice a change of a name that it has saved | `examples::the_form_asks_before_it_drops_changes` | KILLED | examples.rs:190 |
| E12 | the form does not notice a change of a name that it has saved | `lib::app::tests::the_form_example_saves_with_ctrl_s_and_asks_when_the_window_closes` | KILLED | crates/pavo-sdk/src/app/tests.rs:2021 |
| E13 | the form ignores the text of the name | `examples::the_form_takes_text_and_saves` | KILLED | examples.rs:138 |
| E13 | the form ignores the text of the name | `examples::the_form_asks_before_it_drops_changes` | KILLED | examples.rs:167 |
| E13 | the form ignores the text of the name | `lib::app::tests::the_form_example_saves_with_ctrl_s_and_asks_when_the_window_closes` | KILLED | crates/pavo-sdk/src/app/tests.rs:2014 |
| E13 | the form ignores the text of the name | `lib::app::tests::the_examples_run_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2683 |
| E14 | the screens example has no shortcuts | `lib::app::tests::the_screens_example_has_a_shortcut_for_each_screen_and_for_the_theme` | KILLED | crates/pavo-sdk/src/app/tests.rs:2184 |
| E14 | the screens example has no shortcuts | `lib::app::tests::the_examples_run_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2693 |
| A1 | the shell does not forward `theme` | `lib::app::tests::every_method_of_ui_is_forwarded` | KILLED | crates/pavo-sdk/src/app/tests.rs:458 |
| A2 | the shell does not forward `on_key` | `lib::app::tests::every_method_of_ui_is_forwarded` | KILLED | crates/pavo-sdk/src/app/tests.rs:468 |
| A2 | the shell does not forward `on_key` | `lib::app::tests::the_application_sees_a_key_before_the_shortcuts` | KILLED | crates/pavo-sdk/src/app/tests.rs:1029 |
| A3 | the shell does not forward `on_message` | `lib::app::tests::every_method_of_ui_is_forwarded` | KILLED | crates/pavo-sdk/src/app/tests.rs:479 |
| A4 | the shell does not forward `on_platform_event` | `lib::app::tests::every_method_of_ui_is_forwarded` | KILLED | crates/pavo-sdk/src/app/tests.rs:456 |
| A4 | the shell does not forward `on_platform_event` | `lib::app::tests::a_close_request_that_the_application_handled_sends_no_message` | KILLED | crates/pavo-sdk/src/app/tests.rs:1347 |
| A5 | the shell puts the view into another element | `lib::app::tests::a_plain_application_behaves_like_the_ui_alone` | KILLED | crates/pavo-sdk/src/app/tests.rs:602 |
| A6 | the runner asks for a rebuild after every event | `lib::app::tests::a_plain_application_behaves_like_the_ui_alone` | KILLED | crates/pavo-sdk/src/app/tests.rs:602 |
| A6 | the runner asks for a rebuild after every event | `lib::app::tests::the_title_is_computed_once_per_rebuild` | KILLED | crates/pavo-sdk/src/app/tests.rs:698 |
| A7 | a view error is reported at every event | `lib::app::tests::a_rejected_view_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1431 |
| A7 | a view error is reported at every event | `lib::app::tests::an_invalid_window_size_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1464 |
| A7 | a view error is reported at every event | `lib::app::tests::a_focus_loop_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1597 |
| A7 | a view error is reported at every event | `lib::app::tests::failures_go_to_standard_error_by_default` | KILLED | crates/pavo-sdk/src/app/tests.rs:1963 |
| A8 | a view error is never reported | `lib::app::tests::a_rejected_view_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1419 |
| A8 | a view error is never reported | `lib::app::tests::a_failure_after_a_good_frame_is_reported_again` | KILLED | crates/pavo-sdk/src/app/tests.rs:1443 |
| A8 | a view error is never reported | `lib::app::tests::a_different_failure_is_reported_without_a_good_frame_between` | KILLED | crates/pavo-sdk/src/app/tests.rs:1455 |
| A8 | a view error is never reported | `lib::app::tests::an_invalid_window_size_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1464 |
| A8 | a view error is never reported | `lib::app::tests::failures_go_to_standard_error_by_default` | KILLED | crates/pavo-sdk/src/app/tests.rs:1963 |
| A9 | a view error after a good frame is not reported again | `lib::app::tests::a_failure_after_a_good_frame_is_reported_again` | KILLED | crates/pavo-sdk/src/app/tests.rs:1443 |
| A9 | a view error after a good frame is not reported again | `lib::app::tests::failures_go_to_standard_error_by_default` | KILLED | crates/pavo-sdk/src/app/tests.rs:1963 |
| A10 | only the first view error is reported until a good frame | `lib::app::tests::a_different_failure_is_reported_without_a_good_frame_between` | KILLED | crates/pavo-sdk/src/app/tests.rs:1455 |
| A11 | view errors are compared with `==` alone | `lib::app::tests::an_invalid_window_size_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1464 |
| A12 | a focus loop is not reported | `lib::app::tests::a_focus_loop_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1597 |
| A13 | a GPU error is reported at every frame | `lib::app::tests::a_gpu_error_is_reported_once_and_the_application_keeps_running` | KILLED | crates/pavo-sdk/src/app/tests.rs:1626 |
| A14 | a GPU error after a good frame is not reported again | `lib::app::tests::a_gpu_error_is_reported_once_and_the_application_keeps_running` | KILLED | crates/pavo-sdk/src/app/tests.rs:1631 |
| A15 | a GPU error ends the application | `lib::app::tests::a_gpu_error_is_reported_once_and_the_application_keeps_running` | KILLED | crates/pavo-sdk/src/app/tests.rs:1627 |
| A16 | `on_error` does not replace the default report | `lib::app::tests::a_rejected_view_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1419 |
| A16 | `on_error` does not replace the default report | `lib::app::tests::a_gpu_error_is_reported_once_and_the_application_keeps_running` | KILLED | crates/pavo-sdk/src/app/tests.rs:1623 |
| A17 | the default report panics when standard error cannot be written | `lib::app::tests::a_standard_error_that_cannot_be_written_is_ignored` | KILLED | crates/pavo-sdk/src/app/tests.rs:2000 |
| A18 | the title is set when it did not change | `lib::app::tests::an_unchanged_title_is_not_set_again` | KILLED | crates/pavo-sdk/src/app/tests.rs:673 |
| A19 | the title is set only once | `lib::app::tests::the_title_follows_the_state` | KILLED | crates/pavo-sdk/src/app/tests.rs:660 |
| A19 | the title is set only once | `lib::app::tests::the_title_is_computed_once_per_rebuild` | KILLED | crates/pavo-sdk/src/app/tests.rs:700 |
| A20 | the title is computed at every event | `lib::app::tests::the_title_is_computed_once_per_rebuild` | KILLED | crates/pavo-sdk/src/app/tests.rs:698 |
| A21 | `size` exchanges width and height | `lib::app::tests::size_sets_the_size_of_the_window` | KILLED | crates/pavo-sdk/src/app/tests.rs:321 |
| A22 | a frame that has to be drawn again ends a GPU error | `lib::app::tests::only_a_good_frame_ends_a_gpu_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1701 |
| A23 | a hidden frame ends a GPU error | `lib::app::tests::only_a_good_frame_ends_a_gpu_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1701 |
| A24 | a frame with parts missing ends a GPU error | `lib::app::tests::only_a_good_frame_ends_a_gpu_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1701 |
| A25 | surface errors are compared with `==` alone | `lib::app::tests::an_unusable_surface_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1753 |
| A26 | only the first GPU error is reported until a good frame | `lib::app::tests::an_unusable_surface_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1762 |
| A27 | the shell calls `theme` and answers with a theme of pavo-ui | `lib::app::tests::every_method_of_ui_is_forwarded` | KILLED | crates/pavo-sdk/src/app/tests.rs:482 |
| A28 | the default report does not escape a line feed | `lib::app::tests::a_default_report_is_one_line` | KILLED | crates/pavo-sdk/src/app/tests.rs:1984 |
| A29 | the default report does not escape a carriage return | `lib::app::tests::a_default_report_is_one_line` | KILLED | crates/pavo-sdk/src/app/tests.rs:1984 |
| A30 | the shortcuts are asked before the `on_key` of the application | `lib::app::tests::the_application_sees_a_key_before_the_shortcuts` | KILLED | crates/pavo-sdk/src/app/tests.rs:1029 |
| A31 | a shortcut that is held down repeats | `lib::app::tests::a_held_shortcut_fires_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1014 |
| A32 | a shortcut of one plain character is accepted | `lib::app::tests::a_shortcut_of_one_plain_character_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1202 |
| A32 | a shortcut of one plain character is accepted | `lib::app::tests::run_returns_the_first_mistake_in_a_shortcut` | KILLED | crates/pavo-sdk/src/app/tests.rs:1228 |
| A33 | a shortcut of Shift and a character is accepted | `lib::app::tests::a_shortcut_of_one_plain_character_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1202 |
| A34 | a function key alone is rejected like a character | `lib::app::tests::a_shortcut_of_one_plain_character_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1215 |
| A35 | a chord that is bound already is ignored | `lib::app::tests::a_chord_that_is_bound_twice_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1188 |
| A36 | a mistake in a shortcut is dropped with all the shortcuts | `lib::app::tests::a_chord_that_cannot_be_read_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1167 |
| A36 | a mistake in a shortcut is dropped with all the shortcuts | `lib::app::tests::a_chord_that_is_bound_twice_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1188 |
| A36 | a mistake in a shortcut is dropped with all the shortcuts | `lib::app::tests::a_shortcut_of_one_plain_character_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1202 |
| A37 | `run` returns the last mistake in a shortcut | `lib::app::tests::run_returns_the_first_mistake_in_a_shortcut` | KILLED | crates/pavo-sdk/src/app/tests.rs:1228 |
| A38 | the key of a shortcut also goes to the widget with the focus | `lib::app::tests::a_shortcut_works_in_a_text_field_and_types_nothing` | KILLED | crates/pavo-sdk/src/app/tests.rs:972 |
| A38 | the key of a shortcut also goes to the widget with the focus | `lib::app::tests::a_character_typed_with_alt_gr_is_no_shortcut_unless_it_is_bound` | KILLED | crates/pavo-sdk/src/app/tests.rs:998 |
| A38 | the key of a shortcut also goes to the widget with the focus | `lib::app::tests::shortcuts_fire_while_a_modal_is_open_and_can_take_its_escape` | KILLED | crates/pavo-sdk/src/app/tests.rs:1046 |
| A38 | the key of a shortcut also goes to the widget with the focus | `lib::app::tests::a_shortcut_comes_before_the_focus_escape` | KILLED | crates/pavo-sdk/src/app/tests.rs:1127 |
| A39 | the message of a shortcut goes to `update` alone | `lib::app::tests::the_message_of_a_shortcut_can_use_the_context` | KILLED | crates/pavo-sdk/src/app/tests.rs:1153 |
| A40 | a shortcut depends on upper and lower case | `lib::app::tests::a_shortcut_sends_its_message_for_its_chord_alone` | KILLED | crates/pavo-sdk/src/app/tests.rs:946 |
| A41 | upper and lower case are the same only in ASCII | `lib::app::tests::a_shortcut_with_a_letter_of_another_script_works` | KILLED | crates/pavo-sdk/src/app/tests.rs:958 |
| A42 | a key that is no shortcut asks for a frame | `lib::app::tests::a_plain_application_behaves_like_the_ui_alone` | KILLED | crates/pavo-sdk/src/app/tests.rs:602 |
| A42 | a key that is no shortcut asks for a frame | `lib::app::tests::shortcuts_that_are_not_pressed_change_nothing` | KILLED | crates/pavo-sdk/src/app/tests.rs:602 |
| A43 | the start message is sent at each resize | `lib::app::tests::the_start_message_is_sent_once_and_before_the_first_view` | KILLED | crates/pavo-sdk/src/app/tests.rs:1247 |
| A44 | the start message is sent after the first view | `lib::app::tests::the_start_message_is_sent_once_and_before_the_first_view` | KILLED | crates/pavo-sdk/src/app/tests.rs:1236 |
| A44 | the start message is sent after the first view | `lib::app::tests::the_start_message_can_end_the_application` | KILLED | crates/pavo-sdk/src/app/tests.rs:1311 |
| A45 | the start message is not sent when the application handles the event | `lib::app::tests::the_start_message_is_sent_when_the_application_handles_the_event` | KILLED | crates/pavo-sdk/src/app/tests.rs:1266 |
| A46 | the start message goes to `update` alone | `lib::app::tests::the_start_message_can_give_the_focus` | KILLED | crates/pavo-sdk/src/app/tests.rs:1255 |
| A46 | the start message goes to `update` alone | `lib::app::tests::the_start_message_can_end_the_application` | KILLED | crates/pavo-sdk/src/app/tests.rs:1310 |
| A47 | the window closes although the close message was sent | `lib::app::tests::the_close_message_is_sent_instead_of_closing_the_window` | KILLED | crates/pavo-sdk/src/app/tests.rs:1322 |
| A48 | the close message is sent although the application handled the event | `lib::app::tests::a_close_request_that_the_application_handled_sends_no_message` | KILLED | crates/pavo-sdk/src/app/tests.rs:1347 |
| A49 | the close message asks for no frame | `lib::app::tests::the_close_message_is_sent_instead_of_closing_the_window` | KILLED | crates/pavo-sdk/src/app/tests.rs:1323 |
| A50 | the close message is sent once, and then the window closes | `lib::app::tests::the_close_message_is_sent_instead_of_closing_the_window` | KILLED | crates/pavo-sdk/src/app/tests.rs:1328 |
| A51 | the window stays open, but no close message is sent | `lib::app::tests::the_close_message_is_sent_instead_of_closing_the_window` | KILLED | crates/pavo-sdk/src/app/tests.rs:1323 |
| A51 | the window stays open, but no close message is sent | `lib::app::tests::the_close_message_can_end_the_application` | KILLED | crates/pavo-sdk/src/app/tests.rs:1338 |
| A52 | the start message is sent before the application sees the event | `lib::app::tests::the_application_sees_the_first_size_before_the_start_message` | KILLED | crates/pavo-sdk/src/app/tests.rs:1302 |
| A53 | the close message is copied at every event | `lib::app::tests::a_message_is_copied_only_when_it_is_sent_and_can_come_again` | KILLED | crates/pavo-sdk/src/app/tests.rs:1395 |
| A54 | the runner drops the answers of the clipboard | `lib::app::tests::the_form_example_copies_cuts_and_pastes_through_the_facade` | KILLED | crates/pavo-sdk/src/app/tests.rs:2237 |
| A54 | the runner drops the answers of the clipboard | `lib::app::tests::a_cut_in_the_form_example_deletes_only_what_the_clipboard_took` | KILLED | crates/pavo-sdk/src/app/tests.rs:2280 |
| A54 | the runner drops the answers of the clipboard | `lib::app::tests::text_pasted_into_the_form_example_is_what_typing_it_gives` | KILLED | crates/pavo-sdk/src/app/tests.rs:2304 |
| A54 | the runner drops the answers of the clipboard | `lib::app::tests::application_code_uses_the_clipboard_through_the_context` | KILLED | crates/pavo-sdk/src/app/tests.rs:2384 |
| A54 | the runner drops the answers of the clipboard | `lib::app::tests::the_form_example_copies_cuts_and_pastes_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2784 |
| A55 | the shell takes every key with Ctrl, so text fields get no copy, cut or paste | `lib::app::tests::the_form_example_copies_cuts_and_pastes_through_the_facade` | KILLED | crates/pavo-sdk/src/app/tests.rs:2229 |
| A55 | the shell takes every key with Ctrl, so text fields get no copy, cut or paste | `lib::app::tests::text_pasted_into_the_form_example_is_what_typing_it_gives` | KILLED | crates/pavo-sdk/src/app/tests.rs:2304 |
| A55 | the shell takes every key with Ctrl, so text fields get no copy, cut or paste | `lib::app::tests::the_form_example_copies_cuts_and_pastes_on_the_event_loop_of_the_engine` | KILLED | crates/pavo-sdk/src/app/tests.rs:2784 |
| A56 | exhausted resources are not reported | `lib::app::tests::a_frame_with_exhausted_resources_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1645 |
| A57 | exhausted resources are reported at every frame | `lib::app::tests::a_frame_with_exhausted_resources_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1652 |
| A58 | exhausted resources after a good frame are not reported again | `lib::app::tests::a_frame_with_exhausted_resources_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1657 |
| A59 | giving up on the GPU is not reported | `lib::app::tests::giving_up_on_the_gpu_is_reported_apart_from_the_loss` | KILLED | crates/pavo-sdk/src/app/tests.rs:1717 |
| A60 | giving up on the GPU is reported like any other GPU error | `lib::app::tests::giving_up_on_the_gpu_is_reported_apart_from_the_loss` | KILLED | crates/pavo-sdk/src/app/tests.rs:1718 |
| A61 | `min_size` exchanges width and height | `lib::app::tests::each_window_option_sets_its_value_and_nothing_else` | KILLED | crates/pavo-sdk/src/app/tests.rs:350 |
| A62 | `resizable` turns resizing off, whatever its argument is | `lib::app::tests::each_window_option_sets_its_value_and_nothing_else` | KILLED | crates/pavo-sdk/src/app/tests.rs:357 |
| A63 | `icon` does nothing | `lib::app::tests::each_window_option_sets_its_value_and_nothing_else` | KILLED | crates/pavo-sdk/src/app/tests.rs:360 |
| A64 | `msaa` does nothing | `lib::app::tests::each_window_option_sets_its_value_and_nothing_else` | KILLED | crates/pavo-sdk/src/app/tests.rs:366 |
| A65 | `frame` does nothing | `lib::app::tests::frame_sets_who_draws_the_title_bar_and_nothing_else` | KILLED | crates/pavo-sdk/src/app/tests.rs:329 |
| A66 | the chord of `focus_escape` does not reach pavo-ui | `lib::app::tests::focus_escape_changes_the_chord_that_leaves_a_widget` | KILLED | crates/pavo-sdk/src/app/tests.rs:1108 |
| A67 | the first call of `focus_escape` wins | `lib::app::tests::focus_escape_changes_the_chord_that_leaves_a_widget` | KILLED | crates/pavo-sdk/src/app/tests.rs:1111 |
| A68 | a mistake in the chord of `focus_escape` is dropped | `lib::app::tests::a_focus_escape_that_cannot_be_used_is_an_error_like_a_shortcut` | KILLED | crates/pavo-sdk/src/app/tests.rs:1136 |
| A69 | the title waits for the next view | `lib::app::tests::the_title_follows_the_state_while_the_window_draws_no_frames` | KILLED | crates/pavo-sdk/src/app/tests.rs:737 |
| A69 | the title waits for the next view | `lib::app::tests::the_title_can_ask_before_closing_while_the_window_draws_no_frames` | KILLED | crates/pavo-sdk/src/app/tests.rs:761 |
| A70 | the title is computed at every input that reaches the application | `lib::app::tests::input_does_not_compute_the_title_before_the_view` | KILLED | crates/pavo-sdk/src/app/tests.rs:801 |
| A71 | exhausted resources are reported as a device error | `lib::app::tests::a_frame_with_exhausted_resources_is_reported_once` | KILLED | crates/pavo-sdk/src/app/tests.rs:1645 |
| A72 | a restored GPU does not end the GPU error | `lib::app::tests::a_loss_of_the_new_device_is_reported_again` | KILLED | crates/pavo-sdk/src/app/tests.rs:1738 |
| T1 | a child process that ran no test counts as a success | `lib::app::tests::a_child_that_does_not_finish_its_work_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1908 |
| T2 | a child process may run for ever | `lib::app::tests::a_child_that_does_not_finish_its_work_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1901 |
| T3 | a child process that is late is reported, but not stopped | `lib::app::tests::a_child_that_does_not_finish_its_work_is_an_error` | KILLED | crates/pavo-sdk/src/app/tests.rs:1900 |
| T4 | a child process that ended is late when it is seen after the limit | `lib::app::tests::a_child_that_ended_is_in_time_however_late_it_is_seen` | KILLED | crates/pavo-sdk/src/app/tests.rs:1924 |
| T5 | the output of a child process is not read while it runs | `lib::app::tests::a_child_that_fills_its_pipes_finishes` | KILLED | crates/pavo-sdk/src/app/tests.rs:1943 |

## What the first run found

C10 survived `empty_constructors_match_upstream` at first. The test showed the element as the root of the window, and
the root always fills the window, so the height of an empty text area was invisible. The test now puts the element in a
column.

A70 survived `the_title_is_computed_once_per_rebuild` at first. That test moves the mouse, and pavo-ui does not pass
the movement on to the application, so the filter for input was never asked. The new test
`input_does_not_compute_the_title_before_the_view` presses a modifier key, which always arrives.
