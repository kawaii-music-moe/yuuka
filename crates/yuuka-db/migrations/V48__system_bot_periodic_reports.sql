-- 案内役（system_default）に付いたまま残っている定期報告を、その利用者のふだん使っている Bot へ付け替える。
--
-- 案内役は個人データを持たない（issue #138）ため、今は Web-API・チャットのどちらからも案内役では定期報告を
-- 作れない。それ以前に作られた行だけが案内役に残り、届いたお知らせが案内役のチャット（PWA・Android では
-- 表示しない）に保存されて、どこにも見えなくなっていた。
--
-- 付け替え先は利用者が自分で持つ Bot（共有された Bot・案内役は除く）のうち、会話の記録が最も新しいもの。
-- 記録が無ければ最も古く作った Bot にする。自分の Bot が 1 つも無い利用者の行はそのまま残す。
-- 付け替え先に同じ名前の定期報告が既にある行は、一意制約に掛かるため付け替えずに残す（OR IGNORE）。
UPDATE OR IGNORE periodic_reports
   SET bot_id = (
         SELECT b.id
           FROM bots b
          WHERE b.user_id = periodic_reports.user_id
            AND b.id <> 'system_default'
          ORDER BY (SELECT MAX(m.id) FROM message_logs m
                     WHERE m.user_id = b.user_id AND m.bot_id = b.id) DESC NULLS LAST,
                   b.created_at ASC,
                   b.id ASC
          LIMIT 1
       ),
       updated_at = datetime('now', 'localtime')
 WHERE bot_id = 'system_default'
   AND EXISTS (SELECT 1 FROM bots b
                WHERE b.user_id = periodic_reports.user_id AND b.id <> 'system_default');
