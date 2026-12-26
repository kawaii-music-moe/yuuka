-- 定期報告とマクロの定期実行が、予定を数え始める時刻（issue #374）。
--
-- この時刻より後の予定が過ぎていれば 1 回だけ実行し、実行を始めた時刻まで進める。登録・時刻の変更・有効化でも、
-- その時刻へ進める（それより前の予定を、後から実行しない）。
--
-- 今ある行は NULL のままにする。定期報告は、更新した後の最初の確認の時刻を入れ、そこから数え始める（更新する前に
-- 配信した分を、もう一度配信しない）。マクロは、これまでどおり last_run_at（無ければ created_at）から数える。
ALTER TABLE periodic_reports ADD COLUMN due_from TEXT;
ALTER TABLE playbook_schedules ADD COLUMN due_from TEXT;
