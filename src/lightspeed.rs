use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Call {
    pub name: String,
    args: Vec<Value>,
}

impl Call {
    pub fn int(&self, ix: usize) -> Option<i64> {
        match self.args.get(ix)? {
            Value::Array(op) if op.first()?.as_i64() == Some(19) => op.get(1)?.as_str()?.parse().ok(),
            other => other.as_i64(),
        }
    }

    pub fn str(&self, ix: usize) -> Option<&str> {
        self.args.get(ix)?.as_str().filter(|text| !text.is_empty())
    }

    pub fn bool(&self, ix: usize) -> bool {
        self.args.get(ix).and_then(Value::as_bool).unwrap_or(false)
    }
}

pub fn calls(program: &str) -> Vec<Call> {
    fn visit(value: &mut Value, out: &mut Vec<Call>) {
        let Value::Array(items) = value else { return };
        let slot = out.len();
        let is_call = matches!(items.as_slice(), [op, Value::String(_), ..] if op.as_i64() == Some(5));
        if is_call {
            let name = items[1].as_str().unwrap_or_default().to_owned();
            out.push(Call { name, args: Vec::new() });
        }
        items.iter_mut().for_each(|item| visit(item, out));
        if is_call {
            out[slot].args = items.split_off(2);
        }
    }
    let mut out = Vec::new();
    if let Ok(mut program) = serde_json::from_str::<Value>(program) {
        visit(&mut program["step"], &mut out);
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    Ping,
    Pong,
    Open { stream: u16, body: Vec<u8> },
    Data { stream: u16, ack: u16, body: Vec<u8> },
    Ack { stream: u16, ack: u16 },
    End { stream: u16 },
}

const WANTS_ACK: u16 = 0x8000;

impl Frame {
    pub fn ack(&self) -> Option<Frame> {
        match self {
            Frame::Data { stream, ack, .. } if ack & WANTS_ACK != 0 => {
                Some(Frame::Ack { stream: *stream, ack: ack & !WANTS_ACK })
            }
            _ => None,
        }
    }

    pub fn encode(&self, out: &mut Vec<u8>) {
        let mut head = |kind: u8, stream: &u16, len: usize| {
            out.push(kind);
            out.extend(stream.to_le_bytes());
            out.extend(&(len as u32).to_le_bytes()[..3]);
        };
        match self {
            Frame::Ping => out.push(9),
            Frame::Pong => out.push(10),
            Frame::Open { stream, body } => {
                head(15, stream, body.len());
                out.extend(body);
            }
            Frame::Data { stream, ack, body } => {
                head(13, stream, body.len() + 2);
                out.extend(ack.to_le_bytes());
                out.extend(body);
            }
            Frame::Ack { stream, ack } => {
                head(12, stream, 2);
                out.extend(ack.to_le_bytes());
            }
            Frame::End { stream } => {
                out.push(14);
                out.extend(stream.to_le_bytes());
            }
        }
    }

    pub fn decode_all(mut bytes: &[u8]) -> Option<Vec<Frame>> {
        fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
            let (head, tail) = bytes.split_at_checked(n)?;
            *bytes = tail;
            Some(head)
        }
        fn short(bytes: &mut &[u8]) -> Option<u16> {
            Some(u16::from_le_bytes(take(bytes, 2)?.try_into().ok()?))
        }
        let mut frames = Vec::new();
        while !bytes.is_empty() {
            let kind = take(&mut bytes, 1)?[0];
            frames.push(match kind {
                9 => Frame::Ping,
                10 => Frame::Pong,
                14 => Frame::End { stream: short(&mut bytes)? },
                12 | 13 | 15 => {
                    let stream = short(&mut bytes)?;
                    let len = take(&mut bytes, 3)?;
                    let len = u32::from_le_bytes([len[0], len[1], len[2], 0]) as usize;
                    let mut body = take(&mut bytes, len)?;
                    match kind {
                        12 => Frame::Ack { stream, ack: short(&mut body)? },
                        13 => {
                            let ack = short(&mut body)?;
                            Frame::Data { stream, ack, body: body.to_vec() }
                        }
                        _ => Frame::Open { stream, body: body.to_vec() },
                    }
                }
                _ => return None,
            });
        }
        Some(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_calls_and_arguments() {
        let program = r#"{"name":null,"step":[1,[4,0,1,[5,"first",[19,"-7"],[9],"x",true]],
            [23,[2,0],[1,[5,"second",""]]]]}"#;
        let calls = calls(program);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].int(0), Some(-7));
        assert_eq!(calls[0].int(1), None);
        assert_eq!(calls[0].str(2), Some("x"));
        assert!(calls[0].bool(3));
        assert_eq!(calls[1].str(0), None);
    }

    #[test]
    fn matches_recorded_frame_bytes() {
        let mut wire = vec![0x0d, 0x41, 0x00, 0x13, 0x02, 0x00, 0x00, 0x80];
        wire.extend(vec![b' '; 0x0211]);
        let frames = Frame::decode_all(&wire).unwrap();
        assert_eq!(frames[0].ack(), Some(Frame::Ack { stream: 0x41, ack: 0 }));
        let mut ack = Vec::new();
        frames[0].ack().unwrap().encode(&mut ack);
        assert_eq!(ack, [0x0c, 0x41, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn round_trips_several_frames_and_rejects_garbage() {
        let frames = vec![
            Frame::Open { stream: 3, body: b"{}".to_vec() },
            Frame::Data { stream: 3, ack: 0x8000, body: b"{\"a\":1}".to_vec() },
            Frame::End { stream: 3 },
            Frame::Ping,
        ];
        let mut wire = Vec::new();
        frames.iter().for_each(|frame| frame.encode(&mut wire));
        assert_eq!(Frame::decode_all(&wire), Some(frames));
        assert_eq!(Frame::decode_all(&wire[..5]), None);
        assert_eq!(Frame::decode_all(&[0xff]), None);
    }
}
