//! Line-delimited MCP transport. No AI or network operations.
use crate::*;
use std::io::{BufRead, Write};

fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Error::bad(format!("{key} must be a nonempty string")))
}
fn cleaned(l: &Value, id: &str) -> Value {
    let mut x = clean_lesson(l, id, &[]);
    if list(&x["tasks"]).is_empty() || list(&x["done"]).is_empty() {
        x["stub"] = json!(true);
    } else if l["practice"].is_object() {
        x["practice"] = crate::exercise::clean_practice(&l["practice"], 200);
    }
    x
}
fn tool(app: &App, name: &str, a: &Value) -> Result<Value> {
    match name {
        "list_roadmaps" => app.library_list(),
        "search" => app.search(required(a, "query")?),
        "add_idea" => {
            let text = required(a, "text")?;
            let _guard = app.guard();
            let mut notes = list(&app.read_side("ideas.json")["notes"]).to_vec();
            if notes.len() >= 200 {
                return Err(Error::bad("Idea limit is 200 notes"));
            }
            notes.push(json!(cap(text, 4000)));
            app.write_side("ideas.json", &json!({"notes":notes}))?;
            Ok(json!({"notes":notes}))
        }
        "create_roadmap" => {
            let d = &a["roadmap"];
            required(d, "title")?;
            let mut changes = vec![];
            let mut input = d.clone();
            let mut phases = list(&d["phases"]).to_vec();
            if phases.is_empty() {
                for (i, s) in list(&d["stages"])
                    .iter()
                    .filter(|s| s.is_object())
                    .take(12)
                    .enumerate()
                {
                    for p in list(&s["phases"]) {
                        let mut p = p.clone();
                        if p.is_object() {
                            p["stage"] = json!(i);
                        }
                        phases.push(p);
                    }
                }
            }
            let mut out = vec![];
            for p in phases.iter().filter(|p| p.is_object()).take(60) {
                let n = out.len() + 1;
                let mut ls = vec![];
                for l in list(&p["lessons"]) {
                    if !l.is_object() {
                        changes.push("Dropped non-object lesson".to_string());
                        continue;
                    }
                    if ls.len() == 40 {
                        changes.push("Dropped lessons beyond phase limit 40".into());
                        break;
                    }
                    let id = format!("{n}.{}", ls.len() + 1);
                    let x = cleaned(l, &id);
                    for k in [
                        "title", "goal", "concepts", "tasks", "done", "query", "lookups", "warn", "charts", "visuals", "practice",
                    ] {
                        if !l[k].is_null() && l[k] != x[k] {
                            changes.push(format!("Lesson {id}: cleaned or shortened {k}"));
                        }
                    }
                    ls.push(x);
                }
                if !ls.is_empty() {
                    let mut x = p.clone();
                    x["lessons"] = json!(ls);
                    out.push(x);
                }
            }
            if out.is_empty() {
                return Err(Error::bad("Roadmap must contain at least one lesson"));
            }
            input["phases"] = json!(out);
            input["state"] = json!({});
            // Import owns course limits, stage/needs validation and safe persistence.
            let _guard = app.guard();
            let mut tmp = tempfile::NamedTempFile::new_in(&app.data)?;
            tmp.write_all(&serde_json::to_vec(&input)?)?;
            let c = app.import_course(
                tmp.path()
                    .to_str()
                    .ok_or_else(|| Error::bad("Invalid temporary path"))?,
            )?;
            for k in ["title", "summary", "prompt", "level", "needs"] {
                if !d[k].is_null() && d[k] != c[k] {
                    changes.push(format!("Cleaned, dropped or shortened {k}"));
                }
            }
            if phases.len() > 60 {
                changes.push("Dropped phases beyond limit 60".into());
            }
            for (i, phase) in list(&input["phases"]).iter().enumerate() {
                for key in ["title", "blurb", "stage"] {
                    if phase.get(key).is_some() && phase[key] != c["phases"][i][key] {
                        changes.push(format!("Phase {}: dropped or shortened {key}", i + 1));
                    }
                }
            }
            if d.get("stages").is_some()
                && clean_stages(&d["stages"]).len() != list(&d["stages"]).len()
            {
                changes.push("Dropped invalid stages or stages beyond limit 12".into());
            }
            for (i, stage) in list(&d["stages"])
                .iter()
                .filter(|s| s.is_object())
                .take(12)
                .enumerate()
            {
                for key in ["title", "blurb"] {
                    if stage.get(key).is_some() && stage[key] != c["stages"][i][key] {
                        changes.push(format!("Stage {}: cleaned or shortened {key}", i + 1));
                    }
                }
            }
            app.track("roadmap_created", json!({"source":"mcp","category":c["category"],"lessons":lessons(&c).count()}));
            let ls = lessons(&c).collect::<Vec<_>>();
            Ok(
                json!({"id":c["id"],"stages":list(&c["stages"]).len(),"phases":list(&c["phases"]).len(),"written":ls.iter().filter(|l|l["stub"]!=true).count(),"outline":ls.iter().filter(|l|l["stub"]==true).count(),"changes":changes}),
            )
        }
        "write_lessons" => {
            let id = required(a, "id")?;
            let rows = a["lessons"]
                .as_array()
                .ok_or_else(|| Error::bad("lessons must be an array"))?;
            let _guard = app.guard();
            let mut c = app.load(id)?;
            let mut written = vec![];
            let mut skipped = vec![];
            for l in rows {
                let lid = string(&l["id"]);
                let reason = if truth(&c["state"]["done"][&lid]) {
                    Some("completed")
                } else {
                    match lesson(&c, &json!(lid)) {
                        Ok(old) if old["stub"] == true => None,
                        Ok(_) => Some("already written"),
                        Err(_) => Some("unknown lesson"),
                    }
                };
                if let Some(reason) = reason {
                    skipped.push(json!({"id":lid,"reason":reason}));
                    continue;
                }
                let mut x = cleaned(l, &lid);
                if x["stub"] == true {
                    skipped
                        .push(json!({"id":lid,"reason":"missing tasks or done; remains outline"}));
                    continue;
                }
                // What the agent left out keeps the outline's value, as in the app's own phase writer.
                let old = lesson_mut(&mut c, &lid)?;
                for k in ["title", "goal", "files"] {
                    if !truth(&l[k]) {
                        x[k] = old[k].clone();
                    }
                }
                // clean_lesson took the query from the input title, which the agent may have left out.
                if !truth(&x["query"]) {
                    x["query"] = x["title"].clone();
                }
                if truth(&old["added"]) {
                    x["added"] = json!(true);
                }
                *old = x;
                written.push(lid);
            }
            app.save(&c)?;
            Ok(json!({"written":written,"skipped":skipped}))
        }
        "write_practice" => {
            let id = required(a, "id")?;
            let lid = required(a, "lesson")?;
            let new = crate::exercise::clean_practice(a, 200);
            let _guard = app.guard();
            let mut c = app.load(id)?;
            let l = lesson_mut(&mut c, lid)?;
            if l["stub"] == true {
                return Err(Error::bad("Write this outline lesson with write_lessons first"));
            }
            // Adds to the bank and never replaces it, as the app's "New questions" does, so review dates,
            // the mistakes notebook and the learner's exercise code stay valid.
            let mut pr = l["practice"].clone();
            if !pr.is_object() {
                pr = json!({"quiz":[],"exercise":null});
            }
            let mut quiz = list(&pr["quiz"]).to_vec();
            let from = quiz.len();
            for q in list(&new["quiz"]) {
                if quiz.len() < 200 && !quiz.iter().any(|o| o["q"] == q["q"]) {
                    quiz.push(q.clone());
                }
            }
            let added = quiz.len() - from;
            let exercise = if truth(&pr["exercise"]) { "kept existing" } else if truth(&new["exercise"]) { "added" } else { "none" };
            let recall = !truth(&pr["recall"]) && truth(&new["recall"]);
            if added == 0 && exercise != "added" && !recall {
                return Err(Error::bad("Nothing new: no valid new question, recall or exercise"));
            }
            if added > 0 && from > 0 {
                pr["from"] = json!(from);
            }
            if exercise == "added" {
                pr["exercise"] = new["exercise"].clone();
            }
            if recall {
                pr["recall"] = new["recall"].clone();
            }
            pr["quiz"] = json!(quiz);
            l["practice"] = pr;
            app.save(&c)?;
            Ok(json!({"added_questions":added,"total_questions":from + added,"exercise":exercise}))
        }
        "get_roadmap" | "get_progress" => {
            let c = app.load(required(a, "id")?)?;
            if name == "get_progress" {
                let items = app.mistakes()?;
                return Ok(
                    json!({"lessons":lessons(&c).map(|l|{let id=string(&l["id"]);json!({"id":id,"completed":truth(&c["state"]["done"][&id]),"quiz":c["state"]["quiz"][&id],"test":c["state"]["tests"][&id]})}).collect::<Vec<_>>(),"mistakes":list(&items["items"]).iter().filter(|m|m["course"]==c["id"]).collect::<Vec<_>>()}),
                );
            }
            if a.get("lesson").is_some() {
                return Ok(lesson(&c, &json!(required(a, "lesson")?))?.clone());
            }
            Ok(
                json!({"id":c["id"],"title":c["title"],"summary":c["summary"],"level":c["level"],"stages":c["stages"],"phases":list(&c["phases"]).iter().map(|p|json!({"title":p["title"],"stage":p["stage"],"lessons":list(&p["lessons"]).iter().map(|l|json!({"id":l["id"],"title":l["title"],"goal":l["goal"],"stub":l["stub"]==true,"completed":truth(&c["state"]["done"][string(&l["id"])])})).collect::<Vec<_>>()})).collect::<Vec<_>>()}),
            )
        }
        _ => Err(Error::bad("Unknown tool")),
    }
}
fn tools() -> Value {
    let specs=[
        ("list_roadmaps","List saved roadmaps with id, title, summary, done/total lesson counts and next lesson.",json!({}),vec![]),
        ("get_roadmap","Read an outline without learner state, or one full lesson. id is the 12-hex roadmap id; lesson is an optional 1-based phase.lesson id.",json!({"id":{"type":"string"},"lesson":{"type":"string"}}),vec!["id"]),
        ("create_roadmap","Create a learning-by-doing roadmap. Give title, summary, category, prompt (learner request), level, phases or stages containing phases, optional needs. Build toward a concrete goal; scaffold from learner level, give actionable tasks and observable done checks, no answers. Limits: 12 stages, 60 phases, 40 lessons/phase; title 200, summary/goal/blurb/warn 600, prompt 2000, level 3000 chars; tasks 15 entries, concepts/done 8, lookups 4. Lessons without tasks or done become outlines. IDs and empty progress are assigned. Returns id, counts and cleaning changes.",json!({"roadmap":{"type":"object","description":"Course with title, summary, category (one of Languages|Programming|Data & AI|Engineering|Electronics|Mathematics|Physics|Chemistry|Biology|Medicine & Health|Business|Finance|Design & Art|Music|Writing|Cooking|Sports & Fitness|Crafts & Trades|Other), prompt, level, phases [{title,blurb,lessons:[{title,goal,concepts,tasks,done,query,lookups,warn,charts}]}] or stages [{title,blurb,phases}], optional needs [{name,kind,command,why,url,stage}]. needs.url is the https page where a beginner gets the item (official download, install, sign-up or product page), empty when unsure. For a staged course, needs.stage is the first stage that uses the item, counting from 1. String arrays contain strings. query is a YouTube search; charts is an optional list of up to 3 graphs drawn on the lesson page, each {title,kind,x,y,unit,labels,series:[{name,role,as,color,values}],points,links,highlight:[{series,index,color}],compare,note,model}: the app draws it, you give only data. kind is line|area|bar|hbar|stacked|combo|waterfall|funnel|donut|kpi (labels: 2-24 strings, series: 1-6, each one number per label; waterfall/funnel/donut one series) or bullet|scatter|heatmap|treemap|gantt|candlestick (points [{label,group,x,y,size,value,target,low,high,open,close,start,end}], unused fields null, at most 60) or sankey (links [{from,to,value}], no cycle); role is actual|plan|forecast|previous|other, as is bar|line|area, color is empty or accent|ink|good|bad|warn|muted|c1-c6 (empty colours by meaning), compare is empty or plan|previous|forecast, where model is null or a slider version {inputs:[{name,label,min,max,step,value}] (1-5),x,from,to,lines:[{name,formula}] (one per series; formulas use inputs, x, numbers, + - * / ^, brackets, min max abs round sqrt),mark (label where the first two lines cross, or the only line crosses zero),at (input name marking the current x, or empty),gap (label for mark-to-at distance, or empty),predict:null or {question,set:[{name,value}],outcome (formula of inputs),label,expect:up|down|same,working (why, shown after the learner explains)}}; visuals is an optional list of up to 2 diagrams, players or traces, each {title,kind,nodes:[{id,label,group,shape,fields}],edges:[{from,to,label}],frames:[{note,nodes:[{id,label}],edges,marks:[{id,color}],pointers:[{name,at}]}],code,notes:[{line,note}],note}: kind flowchart|sequence|class|er|state|architecture uses nodes and edges (shape box|round|diamond|cylinder|circle; group boxes nodes; fields lists attributes), array|list|tree|graph|stack|queue|hashmap uses 2-30 frames, each the whole structure with stable node ids, trace is a short Python program in code that the app runs and steps through, with notes on lines; practice is optional {quiz:[{q,options,answer,why}],recall:[str],exercise:null or {lang,title,prompt,starter,tests}}: quiz is about 5 multiple-choice questions, 4 options each, answer the 0-based index of the one correct option, why explains it; recall is one open question per concept, asked days later; exercise only for programming lessons, lang python|javascript|bash|ruby|php|lua|perl|r|c|cpp|rust|go|java, one file, standard library, no network or input; the app saves starter as main.<ext> and tests as test.<ext> in one folder and runs the tests file (python: test.py does import main), which prints each failing case and exits 1; full rules are in part D of the write_roadmap prompt; needs.command is a bare executable name, never shell code."}}),vec!["roadmap"]),
        ("write_practice","Add a quiz, recall questions and a code exercise to a written lesson. id is roadmap id, lesson the phase.lesson id. New questions join the lesson's bank (duplicates skipped, 200 max); an existing exercise or recall list is kept so the learner's saved code stays valid. Returns added and total question counts and whether the exercise was added. Format: see practice in create_roadmap.",json!({"id":{"type":"string"},"lesson":{"type":"string"},"quiz":{"type":"array","items":{"type":"object"}},"recall":{"type":"array","items":{"type":"string"}},"exercise":{"type":["object","null"]}}),vec!["id","lesson"]),
        ("write_lessons","Fill only outline lessons. id is roadmap id; lessons are full lesson objects {id,title,goal,concepts,tasks,done,query,lookups,warn,charts,visuals,practice} where id is the existing phase.lesson id from get_roadmap (for example 3.2); title and goal may be left out to keep the outline's. Same cleaning limits as create_roadmap. Completed/written lessons are skipped; missing tasks/done remain outlines. Returns written IDs and skipped IDs with reasons.",json!({"id":{"type":"string"},"lessons":{"type":"array","items":{"type":"object"}}}),vec!["id","lessons"]),
        ("get_progress","Read completed flags, quiz scores, exercise test results and recorded mistakes for roadmap id. Excludes notes and tutor chats.",json!({"id":{"type":"string"}}),vec!["id"]),
        ("add_idea","Append nonempty text to idea notes. Maximum 200 notes, 4000 characters per note (longer text shortened). Returns notes; full collection is an error.",json!({"text":{"type":"string"}}),vec!["text"]),
        ("search","Search all words of query across roadmap lessons, learner notes, tutor chats and ideas. Returns the app search result objects.",json!({"query":{"type":"string"}}),vec!["query"]),
    ];
    json!({"tools":specs.into_iter().map(|(name,description,properties,required)|json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}})).collect::<Vec<_>>()})
}
fn dispatch(app: &App, m: &Value) -> std::result::Result<Value, i32> {
    let method = m["method"].as_str().ok_or(-32602)?;
    let empty = json!({});
    let p = m.get("params").unwrap_or(&empty);
    if !p.is_object() {
        return Err(-32602);
    }
    Ok(match method {
        "initialize" => {
            let v = p["protocolVersion"].as_str().unwrap_or("");
            json!({"protocolVersion":if ["2025-06-18","2025-03-26","2024-11-05"].contains(&v){v}else{"2025-06-18"},"capabilities":{"tools":{},"prompts":{}},"serverInfo":{"name":"roadmap","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" | "notifications/initialized" => json!({}),
        "tools/list" => tools(),
        "tools/call" => {
            let name = p["name"].as_str().ok_or(-32602)?;
            let a = p.get("arguments").unwrap_or(&empty);
            if !a.is_object() {
                return Err(-32602);
            }
            match tool(app, name, a) {
                Ok(v) => json!({"content":[{"type":"text","text":v.to_string()}]}),
                Err(e) => json!({"isError":true,"content":[{"type":"text","text":e.message}]}),
            }
        }
        "prompts/list" => {
            json!({"prompts":[{"name":"write_roadmap","description":"Design a learning-by-doing roadmap and save it.","arguments":[{"name":"topic","description":"Learner goal and current level","required":true},{"name":"size","description":"sprint, month, deep or mastery","required":false}]}]})
        }
        "prompts/get" => {
            if p["name"] != "write_roadmap" {
                return Err(-32602);
            }
            let a = &p["arguments"];
            let topic = required(a, "topic").map_err(|_| -32602)?;
            let size = a["size"].as_str().unwrap_or("month");
            if !["sprint", "month", "deep", "mastery"].contains(&size) {
                return Err(-32602);
            }
            let prompt = format!(
                "Topic: {topic}\nSize: {}\n\nBuild this course by calling the roadmap tools. \
                 For a short course, call create_roadmap once with every lesson fully written (A). \
                 For a long course, call create_roadmap with titles and goals only (B), then call \
                 write_lessons one phase at a time (C). Set prompt to the learner's request and level \
                 to their level. Where the rules request JSON, pass it as tool arguments.\n\n{}\n\n\
                 --- A. Writing a whole short course ---\n{}\n\n\
                 --- B. Outlining a long course ---\n{}\n\n\
                 --- C. Writing the lessons of one phase ---\n{}\n\n\
                 --- D. Practice for each written lesson ---\n\
                 Give each fully written lesson a practice object, inside the lesson or later with write_practice. \
                 Its rules follow; the lesson they mention is the one you just wrote.\n{}",
                ai::size_rule(size).1,
                prompts::COURSE_ACCURACY,
                prompts::COURSE_PROMPT,
                prompts::OUTLINE_PROMPT,
                prompts::EXPAND_PROMPT,
                prompts::PRACTICE_PROMPT,
            );
            json!({"messages":[{"role":"user","content":{"type":"text","text":prompt}}]})
        }
        _ => return Err(-32601),
    })
}
pub fn serve(app: &App, reader: impl BufRead, mut writer: impl Write) -> std::io::Result<()> {
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Err(_) => {
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}})
            }
            Ok(m) => {
                let Some(id) = m.get("id") else {
                    continue;
                };
                match dispatch(app, &m) {
                    Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
                    Err(code) => {
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":if code==-32601{"Method not found"}else{"Invalid params"}}})
                    }
                }
            }
        };
        serde_json::to_writer(&mut writer, &reply)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }
    Ok(())
}
