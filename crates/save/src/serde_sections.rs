//! Length-framed serde sections alongside the existing field codec.
//! The payload is postcard (varint integers, little-endian floats); only `Bin` knows it.
use super::Bin;
use serde::{Serialize, de::DeserializeOwned};

impl Bin {
    /// Serialize ordered records only: HashMap/HashSet iteration would make
    /// save bytes and the save-based World checksum nondeterministic.
    pub fn serde<T: Serialize + DeserializeOwned>(&mut self, value: &mut T) {
        if self.is_err() {
            return;
        }
        if self.writing() {
            match postcard::to_stdvec(value) {
                Ok(bytes) => {
                    let mut len = bytes.len() as u64;
                    self.num(&mut len);
                    self.buf.extend_from_slice(&bytes);
                }
                Err(error) => self.fail(&format!("save serde section: {error}")),
            }
        } else {
            let mut len = 0u64;
            self.num(&mut len);
            if self.is_err() {
                return;
            }
            let Some((end, section)) = usize::try_from(len)
                .ok()
                .and_then(|len| self.pos.checked_add(len))
                .and_then(|end| Some((end, self.buf.get(self.pos..end)?)))
            else {
                self.fail("save serde section exceeds payload");
                return;
            };
            match postcard::take_from_bytes(section) {
                Ok((decoded, [])) => {
                    *value = decoded;
                    self.pos = end;
                }
                Ok(_) => self.fail("save serde section has trailing bytes"),
                Err(error) => self.fail(&format!("save serde section: {error}")),
            }
        }
    }

    /// One serde value in place, without a length frame: postcard is self-delimiting.
    pub fn serde_inline<T: Serialize + DeserializeOwned>(&mut self, value: &mut T) {
        if self.is_err() {
            return;
        }
        if self.writing() {
            match postcard::to_stdvec(value) {
                Ok(bytes) => self.buf.extend_from_slice(&bytes),
                Err(error) => self.fail(&format!("save serde value: {error}")),
            }
        } else {
            let Some(tail) = self.buf.get(self.pos..) else {
                self.fail("save serde value: starts past the payload");
                return;
            };
            match postcard::take_from_bytes(tail) {
                Ok((decoded, rest)) => {
                    *value = decoded;
                    self.pos = self.buf.len() - rest.len();
                }
                Err(error) => self.fail(&format!("save serde value: {error}")),
            }
        }
    }
}
